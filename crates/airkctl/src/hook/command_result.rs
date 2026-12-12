// SPDX-License-Identifier: Apache-2.0
//! Windows Claude Code's bounded Bash result and its installed I1 exchange.
use airk_core::agent_assist::{
    hook::{HookClient, HookEvent, HookReply, failure_link::FailureLinkEvidence},
    receipt::{
        BashHookCapture, CaptureState, CommandResultExtension, Termination,
        cargo_hook_invocation_id, console_test_command, parse_bash_hook_capture,
    },
};
use airk_core::identity::Sha256Digest;
use airk_core::service::{ControlMethod, ControlResponse};
use serde_json::Value;
use std::{env, fs, io, path::Path, time::Duration};
use tokio::time::Instant;

#[cfg(test)]
mod tests;

pub(super) const HOOK_BUDGET: Duration = Duration::from_secs(5);
const OBSERVATION_BUDGET: Duration = Duration::from_secs(1);
const MAX_COMMAND_BYTES: usize = 4_096;

pub(super) fn start(
    client: HookClient,
    input: &Value,
    windows: bool,
) -> Option<FailureLinkEvidence> {
    if !windows
        || client != HookClient::ClaudeCode
        || input.get("hook_event_name")?.as_str()? != "PreToolUse"
        || input.get("tool_name")?.as_str()? != "Bash"
    {
        return None;
    }
    let args = input.get("tool_input")?;
    plain_cargo_test(args.get("command")?.as_str()?)?;
    if !matches!(
        args.get("run_in_background"),
        None | Some(Value::Bool(false))
    ) || !cargo_link_context(input)
    {
        return None;
    }
    let id = |key| {
        input
            .get(key)?
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
    };
    Some(FailureLinkEvidence::CommandStart {
        invocation_id: cargo_hook_invocation_id(id("session_id")?, id("tool_use_id")?),
    })
}

pub(super) fn extract(
    client: HookClient,
    input: &Value,
    windows: bool,
) -> Option<CommandResultExtension> {
    if !windows || client != HookClient::ClaudeCode || input.get("tool_name")?.as_str()? != "Bash" {
        return None;
    }
    let session_id = input.get("session_id")?.as_str()?;
    let tool_use_id = input.get("tool_use_id")?.as_str()?;
    let args = input.get("tool_input")?;
    let command = args.get("command")?.as_str()?;
    let console_tokens;
    let argv = if let Some(argv) = plain_cargo_test(command) {
        argv
    } else {
        console_tokens = plain_console_argv(command)?;
        let argv: Vec<_> = console_tokens.iter().map(String::as_str).collect();
        console_test_command(&argv).then_some(argv)?
    };
    let background_requested = match args.get("run_in_background") {
        Some(value) => value.as_bool()?,
        None => false,
    };
    let (merged_output, termination, capture) = match input.get("hook_event_name")?.as_str()? {
        "PostToolUse" => bash_result(input.get("tool_response")?)?,
        "PostToolUseFailure" => failure_result(input)?,
        _ => return None,
    };

    // A background launch can report a tool result while the process is live.
    let termination = if background_requested && matches!(termination, Termination::Exit { .. }) {
        Termination::Unknown
    } else {
        termination
    };
    let mut receipt: CommandResultExtension = parse_bash_hook_capture(BashHookCapture {
        argv: &argv,
        session_id,
        tool_use_id,
        termination,
        capture,
        merged_output,
    })
    .into();
    if let CommandResultExtension::Observed(observation) = &mut receipt
        && observation.cargo_lib_rebuild.is_some()
        && !cargo_link_context(input)
    {
        observation.cargo_lib_rebuild = None;
    }
    Some(receipt)
}

// A compiler, wrapper or runner selected by ambient configuration can break
// the link between a Cargo prelude and the test code that actually ran.
fn cargo_link_context(input: &Value) -> bool {
    let Some(cwd) = input.get("cwd").and_then(Value::as_str).map(Path::new) else {
        return false;
    };
    if !cwd.is_absolute()
        || env::vars_os().any(|(key, _)| {
            let key = key.to_string_lossy().to_ascii_uppercase();
            matches!(
                key.as_str(),
                "RUSTC"
                    | "RUSTC_WRAPPER"
                    | "RUSTC_WORKSPACE_WRAPPER"
                    | "CARGO_BUILD_RUSTC"
                    | "CARGO_BUILD_RUSTC_WRAPPER"
                    | "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER"
            ) || (key.starts_with("CARGO_TARGET_") && key.ends_with("_RUNNER"))
        })
    {
        return false;
    }
    let cargo_home = match env::var_os("CARGO_HOME") {
        Some(path) if !path.is_empty() => Some(cwd.join(path)),
        _ => env::home_dir().map(|home| home.join(".cargo")),
    };
    cargo_home.is_some_and(|home| cargo_config_absent(cwd, &home))
}

fn cargo_config_absent(cwd: &Path, cargo_home: &Path) -> bool {
    fn missing(path: &Path) -> bool {
        fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    }
    fn no_config(directory: &Path) -> bool {
        missing(&directory.join("config")) && missing(&directory.join("config.toml"))
    }
    fn standalone(cwd: &Path) -> bool {
        const MAX_ANCESTORS: usize = 64;
        cwd.ancestors().enumerate().all(|(depth, path)| {
            depth < MAX_ANCESTORS
                && no_config(&path.join(".cargo"))
                && (depth == 0 || missing(&path.join("Cargo.toml")))
        })
    }
    // Check both the path reported by the shell and the resolved directory.
    cargo_home.is_absolute()
        && no_config(cargo_home)
        && standalone(cwd)
        && cwd.canonicalize().is_ok_and(|path| standalone(&path))
}

fn bash_result(response: &Value) -> Option<(&str, Termination, CaptureState)> {
    let stdout = response.get("stdout")?.as_str()?;
    if !response.get("stderr")?.as_str()?.is_empty() || response.get("isImage")?.as_bool()? {
        return None;
    }
    let termination = if response.get("interrupted")?.as_bool()? {
        Termination::Cancellation
    } else if response.get("timedOutAfterMs").is_some() {
        Termination::Timeout
    } else {
        // No exit field. A backgroundTaskId is also a live invocation.
        Termination::Unknown
    };
    let capture = if response.get("persistedOutputSize").is_some()
        || response.get("persistedOutputPath").is_some()
    {
        CaptureState::Truncated
    } else if stdout.is_empty()
        || response.get("noOutputExpected").and_then(Value::as_bool) == Some(true)
    {
        CaptureState::Missing
    } else {
        CaptureState::Unknown
    };
    Some((stdout, termination, capture))
}

fn failure_result(input: &Value) -> Option<(&str, Termination, CaptureState)> {
    let error = input.get("error")?.as_str()?;
    let (line, body) = error.split_once('\n').unwrap_or((error, ""));
    let exit = line
        .trim_end_matches('\r')
        .strip_prefix("Exit code ")
        .and_then(|text| {
            let code = text
                .parse::<i32>()
                .ok()
                .filter(|code| code.to_string() == text)
                .or_else(|| (text == "3221225786").then_some(-1_073_741_510))?;
            (code != 0).then_some(code)
        });
    let termination = if input.get("is_interrupt")?.as_bool()? {
        Termination::Cancellation
    } else {
        exit.map_or(Termination::Unknown, |code| Termination::Exit { code })
    };
    let capture = if body.is_empty() {
        CaptureState::Missing
    } else {
        CaptureState::Unknown
    };
    Some((body, termination, capture))
}

fn plain_cargo_test(command: &str) -> Option<Vec<&str>> {
    if command.len() > MAX_COMMAND_BYTES
        || !command
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" \t-_.:,".contains(&byte))
    {
        return None;
    }
    let argv: Vec<_> = command.split_ascii_whitespace().collect();
    matches!(argv.as_slice(), ["cargo" | "cargo.exe", "test", ..]).then_some(argv)
}

/// Recognize direct Bash command words with literal quoting only.
fn plain_console_argv(command: &str) -> Option<Vec<String>> {
    if command.len() > MAX_COMMAND_BYTES {
        return None;
    }
    let mut argv = Vec::new();
    let mut word = None::<String>;
    let mut quote = None;
    for ch in command.chars() {
        match (quote, ch) {
            (Some(open), close) if open == close => quote = None,
            (Some('"'), '$' | '`' | '\\') => return None,
            (Some(_), literal) if !literal.is_control() => word.as_mut()?.push(literal),
            (None, '\'' | '"') => {
                quote = Some(ch);
                word.get_or_insert_with(String::new);
            }
            (None, ' ' | '\t') => argv.extend(word.take()),
            (None, '~') => {
                let prefix = word.as_mut()?;
                if prefix.is_empty() || prefix.ends_with(['=', ':']) {
                    return None;
                }
                prefix.push('~');
            }
            (None, literal) if literal.is_alphanumeric() || "-_.:/,=+".contains(literal) => {
                word.get_or_insert_with(String::new).push(literal);
            }
            _ => return None,
        }
    }
    if quote.is_some() {
        return None;
    }
    argv.extend(word);
    Some(argv)
}

pub(super) fn request_hook(
    control: &Path,
    mut event: HookEvent,
    version: &str,
    receipt_service: Option<Sha256Digest>,
) -> Option<HookReply> {
    let budget = if receipt_service.is_some() {
        HOOK_BUDGET
    } else {
        OBSERVATION_BUDGET
    };
    let deadline = Instant::now() + budget;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let reply = runtime.block_on(async {
        if let Some(service_sha256) = receipt_service {
            request_receipt(control, event, version, service_sha256, deadline).await
        } else {
            event.command_result = None;
            event.failure_link = None;
            airk_ipc::control::request_once_before(
                control,
                ControlMethod::AgentHook { event },
                version,
                None,
                deadline,
            )
            .await
            .ok()
        }
    });
    match reply? {
        ControlResponse::AgentHook { reply } => Some(reply),
        _ => None,
    }
}

/// A failed reply is ambiguous about admission. Send the original event once.
async fn request_receipt(
    control: &Path,
    event: HookEvent,
    version: &str,
    service_sha256: Sha256Digest,
    deadline: Instant,
) -> Option<ControlResponse> {
    airk_ipc::control::request_once_before(
        control,
        ControlMethod::AgentHookReceipt {
            service_sha256,
            event,
        },
        version,
        None,
        deadline,
    )
    .await
    .ok()
}

// SPDX-License-Identifier: Apache-2.0
//! Windows Claude Code's bounded Bash result and its installed I1 exchange.
use airk_core::agent_assist::{
    hook::{HookClient, HookEvent, HookReply},
    receipt::{
        CaptureState, CargoHookCapture, CommandResultExtension, Termination,
        parse_cargo_hook_capture,
    },
};
use airk_core::identity::Sha256Digest;
use airk_core::service::{ControlMethod, ControlResponse};
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::time::Instant;

#[cfg(test)]
mod tests;

pub(super) const HOOK_BUDGET: Duration = Duration::from_secs(5);
const MAX_COMMAND_BYTES: usize = 4_096;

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
    let argv = plain_cargo_test(args.get("command")?.as_str()?)?;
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
    Some(
        parse_cargo_hook_capture(CargoHookCapture {
            argv: &argv,
            session_id,
            tool_use_id,
            termination,
            capture,
            merged_output,
        })
        .into(),
    )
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
            text.parse::<i32>()
                .ok()
                .filter(|code| *code != 0 && code.to_string() == text)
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

pub(super) fn request_hook(
    control: &Path,
    mut event: HookEvent,
    version: &str,
    receipt_service: Option<Sha256Digest>,
) -> Option<HookReply> {
    let reply = if let Some(service_sha256) = receipt_service {
        let deadline = Instant::now() + HOOK_BUDGET;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        runtime.block_on(request_receipt(
            control,
            event,
            version,
            service_sha256,
            deadline,
        ))
    } else {
        event.command_result = None;
        crate::service::request(control, ControlMethod::AgentHook { event }, version).ok()
    };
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

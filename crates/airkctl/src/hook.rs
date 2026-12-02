// SPDX-License-Identifier: Apache-2.0
//! `airkctl hook <client> [event]`: the hook adapter (`docs/arbiter/back-to-rust.md`
//! Phase 2 step 2.4 and Phase 6 step 6.2; contract `airk-core/src/agent_assist/CONTRACT.md`
//! decision A4).
//!
//! The client starts this command for one event and passes the event as JSON on
//! standard input. The adapter translates it into the neutral
//! `airk.agent.hook/1` event, sends it to the service, and
//! prints what the client expects, or nothing:
//!
//! - Claude Code and Codex: `hookSpecificOutput` with `additionalContext`. Their inputs share
//!   field names (`session_id`, `hook_event_name`, `tool_input`, `agent_id`).
//! - GitHub Copilot (CLI and VS Code): `{"additionalContext": ...}`. Its camelCase input names no
//!   event, so the installed command passes the event name as `[event]`.
//!
//! It keeps no state; the session lives in the service. It fails open: any error, an unreachable
//! service, a refusal or a malformed input prints nothing and exits 0, so a session goes on
//! untouched.
use airk_core::agent_assist::hook::{
    HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, HookReply, MAX_EVENT_PATHS, StartSource,
    ToolKind,
};
use serde_json::{Value, json};

mod command_result;
mod edits;
pub(crate) mod indexed_result;
mod observations;
mod prompt_context;

/// Bytes of client input read; a larger input is not an event AIRK acts on.
const MAX_INPUT_BYTES: usize = 1024 * 1024;

fn start_source(source: Option<&str>) -> StartSource {
    match source {
        // Copilot says `new` for a new session.
        Some("startup" | "new") => StartSource::Startup,
        Some("resume") => StartSource::Resume,
        Some("clear") => StartSource::Clear,
        Some("compact") => StartSource::Compact,
        _ => StartSource::Other,
    }
}

/// The files an `apply_patch` patch names (Codex, and Copilot with OpenAI models): its
/// `*** Add File:`, `*** Update File:`, `*** Delete File:` and `*** Move to:` lines, in order.
pub(crate) fn patch_paths(patch: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for line in patch.lines() {
        let line = line.trim_end_matches('\r');
        let Some(path) = [
            "*** Add File: ",
            "*** Update File: ",
            "*** Delete File: ",
            "*** Move to: ",
        ]
        .iter()
        .find_map(|prefix| line.strip_prefix(prefix))
        .map(str::trim) else {
            continue;
        };
        if !path.is_empty() && !paths.iter().any(|known| known == path) {
            paths.push(path.to_owned());
        }
        if paths.len() == MAX_EVENT_PATHS {
            break;
        }
    }
    paths
}

/// A tool's paths: the first of the usual path fields, or the files of a patch.
fn tool_paths(tool: ToolKind, arguments: Option<&Value>) -> Vec<String> {
    let Some(arguments) = arguments else {
        return Vec::new();
    };
    if let Some(patch) = arguments.as_str() {
        return if tool == ToolKind::Edit {
            patch_paths(patch)
        } else {
            Vec::new()
        };
    }
    if let Some(path) = ["file_path", "notebook_path", "path", "filePath"]
        .iter()
        .find_map(|key| arguments.get(*key)?.as_str())
    {
        return vec![path.to_owned()];
    }
    if tool == ToolKind::Edit {
        // Codex's `apply_patch` carries the patch as `command` (Codex 0.171.0, probe codex-hooks-r4).
        if let Some(patch) = ["command", "input", "patch"]
            .iter()
            .find_map(|key| arguments.get(*key)?.as_str())
        {
            return patch_paths(patch);
        }
    }
    Vec::new()
}

/// What a tool did, by client. Names from the clients' tools as recorded in the probes
/// (back-to-rust.md sections 5.8 and 5.10).
fn tool_kind(client: HookClient, name: &str) -> ToolKind {
    if let Some(kind) = observations::indexed_kind(name) {
        return kind;
    }
    match client {
        HookClient::ClaudeCode => match name {
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => ToolKind::Edit,
            "Read" | "NotebookRead" => ToolKind::Read,
            "Grep" | "Glob" | "LS" => ToolKind::Search,
            _ => ToolKind::Other,
        },
        // Codex reads and searches through the shell, which AIRK does not parse.
        HookClient::Codex => match name {
            "apply_patch" | "Edit" | "Write" => ToolKind::Edit,
            _ => ToolKind::Other,
        },
        HookClient::Copilot => match name {
            "apply_patch" | "edit" | "create" | "write" | "str_replace" | "str_replace_editor"
            | "insert" | "Edit" | "Write" | "MultiEdit" => ToolKind::Edit,
            "view" | "read" | "Read" => ToolKind::Read,
            "rg" | "grep" | "glob" | "Grep" | "Glob" => ToolKind::Search,
            _ => ToolKind::Other,
        },
    }
}

/// Translate one Claude Code or Codex hook input (the same field names) into the neutral event.
/// `None` for an event AIRK does not handle.
pub(crate) fn translate_snake(client: HookClient, input: &Value) -> Option<HookEvent> {
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let session = text("session_id")?;
    let cwd = text("cwd")?;
    let name = input["tool_name"].as_str();
    let tool = || {
        observations::cli_kind(client, input).or_else(|| name.map(|name| tool_kind(client, name)))
    };
    let paths = |tool| observed_tool_paths(name, tool, input.get("tool_input"));
    let command_result = command_result::extract(client, input, cfg!(windows));
    let event = match input.get("hook_event_name").and_then(Value::as_str)? {
        "SessionStart" => HookEventKind::SessionStart {
            source: start_source(input.get("source").and_then(Value::as_str)),
        },
        "SubagentStart" => HookEventKind::SubagentStart {
            agent_type: text("agent_type"),
        },
        "UserPromptSubmit" => {
            prompt_event(input.get("prompt").and_then(Value::as_str).unwrap_or(""))
        }
        "PreToolUse" => {
            let tool = tool()?;
            HookEventKind::PreToolUse {
                tool,
                paths: paths(tool),
            }
        }
        "PostToolUse" => {
            let tool = tool()?;
            HookEventKind::PostToolUse {
                tool,
                paths: paths(tool),
            }
        }
        "PostToolUseFailure" if command_result.is_some() => HookEventKind::PostToolUse {
            tool: ToolKind::Other,
            paths: Vec::new(),
        },
        "PreCompact" => HookEventKind::PreCompact,
        "SessionEnd" => HookEventKind::SessionEnd,
        _ => return None,
    };
    let (observations, tool_evidence) = observations::capture(client, &event, input);
    let failure_link = edits::capture(client, &event, input)
        .or_else(|| command_result::start(client, input, cfg!(windows)));
    Some(HookEvent {
        schema: HOOK_SCHEMA.into(),
        client,
        session,
        agent: text("agent_id"),
        cwd,
        observations,
        tool_evidence,
        failure_link,
        command_result,
        event,
        profile: None,
    })
}

/// Translate one Claude Code hook input into the neutral event.
#[cfg(test)]
pub(crate) fn translate_claude(input: &Value) -> Option<HookEvent> {
    translate_snake(HookClient::ClaudeCode, input)
}

/// Copilot's camelCase event names (its hook files), with the Claude Code names it also accepts.
fn copilot_event(name: &str) -> Option<&'static str> {
    Some(match name {
        "sessionStart" | "SessionStart" => "SessionStart",
        "subagentStart" | "SubagentStart" => "SubagentStart",
        "userPromptSubmitted" | "UserPromptSubmit" => "UserPromptSubmit",
        "preToolUse" | "PreToolUse" => "PreToolUse",
        "postToolUse" | "PostToolUse" => "PostToolUse",
        "preCompact" | "PreCompact" => "PreCompact",
        "sessionEnd" | "SessionEnd" => "SessionEnd",
        _ => return None,
    })
}

/// Translate one Copilot hook input. Under a Claude Code event name Copilot sends Claude Code's
/// field names, with `hook_event_name`; otherwise camelCase fields and no event name, which the
/// installed command passes as `event`.
pub(crate) fn translate_copilot(event: Option<&str>, input: &Value) -> Option<HookEvent> {
    if input.get("hook_event_name").is_some() {
        return translate_snake(HookClient::Copilot, input);
    }
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let session = text("sessionId")?;
    let cwd = text("cwd")?;
    // `toolArgs` is an object for most tools and the patch text itself for `apply_patch`.
    let name = input["toolName"].as_str();
    let tool = || name.map(|name| tool_kind(HookClient::Copilot, name));
    let paths = |tool| observed_tool_paths(name, tool, input.get("toolArgs"));
    let kind = match copilot_event(event?)? {
        "SessionStart" => HookEventKind::SessionStart {
            source: start_source(input.get("source").and_then(Value::as_str)),
        },
        "SubagentStart" => HookEventKind::SubagentStart {
            agent_type: text("agentType").or_else(|| text("agentName")),
        },
        "UserPromptSubmit" => {
            prompt_event(input.get("prompt").and_then(Value::as_str).unwrap_or(""))
        }
        "PreToolUse" => {
            let tool = tool()?;
            HookEventKind::PreToolUse {
                tool,
                paths: paths(tool),
            }
        }
        "PostToolUse" => {
            let tool = tool()?;
            HookEventKind::PostToolUse {
                tool,
                paths: paths(tool),
            }
        }
        "PreCompact" => HookEventKind::PreCompact,
        "SessionEnd" => HookEventKind::SessionEnd,
        _ => return None,
    };
    let (observations, tool_evidence) = observations::capture(HookClient::Copilot, &kind, input);
    Some(HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::Copilot,
        session,
        agent: text("agentId"),
        cwd,
        observations,
        tool_evidence,
        failure_link: None,
        command_result: None,
        event: kind,
        profile: None,
    })
}

/// Translate a client's input. `None` for a client or event AIRK does not handle.
pub(crate) fn translate(
    client: HookClient,
    event: Option<&str>,
    input: &Value,
) -> Option<HookEvent> {
    match client {
        HookClient::ClaudeCode | HookClient::Codex => translate_snake(client, input),
        HookClient::Copilot => translate_copilot(event, input),
    }
}

fn prompt_event(prompt: &str) -> HookEventKind {
    use airk_core::agent_assist::hook::{extract_prompt, intent::RequestIntents};
    let (names, mut clues) = extract_prompt(prompt);
    clues.situation = RequestIntents::recognize(prompt);
    HookEventKind::UserPromptSubmit { names, clues }
}

fn observed_tool_paths(
    name: Option<&str>,
    tool: ToolKind,
    arguments: Option<&Value>,
) -> Vec<String> {
    // Indexed paths are relative to a selected index's source, not the client's cwd.
    if name.and_then(observations::indexed_kind).is_some() {
        Vec::new()
    } else {
        tool_paths(tool, arguments)
    }
}

/// The session's settings profile from `AIRK_ASSIST_PROFILE`, when it is a valid name.
pub(crate) fn profile_from_env() -> Option<String> {
    std::env::var(airk_core::agent_assist::settings::PROFILE_ENV)
        .ok()
        .filter(|p| {
            !p.is_empty()
                && p.len() <= 64
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
}

/// Claude Code's output for a reply: the addition as `additionalContext` for the same event, or nothing.
pub(crate) fn render_claude(input: &Value, reply: &HookReply) -> Option<String> {
    let added = reply.add.as_ref().filter(|text| !text.is_empty())?;
    let name = input.get("hook_event_name")?.as_str()?;
    // Claude Code takes additional context from these events only (section 5.8, step 0.1); Codex
    // that accepts it, including Claude Code's failed post-tool event.
    if !matches!(
        name,
        "SessionStart"
            | "SubagentStart"
            | "UserPromptSubmit"
            | "PreToolUse"
            | "PostToolUse"
            | "PostToolUseFailure"
    ) {
        return None;
    }
    Some(
        json!({"hookSpecificOutput": {"hookEventName": name, "additionalContext": added}})
            .to_string(),
    )
}

/// Copilot's output: `{"additionalContext": ...}` on the events that take it (session start,
/// sub-agent start, prompt and after a tool), or nothing.
pub(crate) fn render_copilot(
    event: Option<&str>,
    input: &Value,
    reply: &HookReply,
) -> Option<String> {
    let added = reply.add.as_ref().filter(|text| !text.is_empty())?;
    let name = input
        .get("hook_event_name")
        .and_then(Value::as_str)
        .or(event)
        .and_then(copilot_event)?;
    if !matches!(
        name,
        "SessionStart" | "SubagentStart" | "UserPromptSubmit" | "PostToolUse"
    ) {
        return None;
    }
    Some(json!({"additionalContext": added}).to_string())
}

/// The client's output for a reply.
pub(crate) fn render(
    client: HookClient,
    event: Option<&str>,
    input: &Value,
    reply: &HookReply,
) -> Option<String> {
    match client {
        HookClient::ClaudeCode | HookClient::Codex => render_claude(input, reply),
        HookClient::Copilot => render_copilot(event, input, reply),
    }
}

/// Run the adapter: read the client's event, ask the service, print. Always exit 0.
pub(crate) fn run(
    client: &str,
    event: Option<&str>,
    control: Option<std::path::PathBuf>,
    version: &str,
    stdin: &mut dyn std::io::Read,
    stdout: &mut dyn std::io::Write,
) -> u8 {
    use std::io::Read;
    let Some(client) = HookClient::parse(client) else {
        return 0;
    };
    let mut bytes = Vec::new();
    if stdin
        .take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > MAX_INPUT_BYTES
    {
        return 0;
    }
    let Ok(input) = serde_json::from_slice::<Value>(&bytes) else {
        return 0;
    };
    let Some(mut neutral) = translate(client, event, &input) else {
        return 0;
    };
    neutral.profile = profile_from_env();
    let has_witness = neutral.command_result.is_some() || neutral.failure_link.is_some();
    let installation = if control.is_none() || has_witness {
        match crate::install::discover() {
            crate::install::Discovery::Verified(verified) => Some(verified),
            _ => None,
        }
    } else {
        None
    };
    let control = control.or_else(|| {
        installation
            .as_ref()
            .map(|verified| std::path::PathBuf::from(&verified.record.locations.state))
    });
    let Some(control) = control else { return 0 };
    let reply = if matches!(neutral.event, HookEventKind::UserPromptSubmit { .. })
        && let Some(prompt) = input.get("prompt").and_then(Value::as_str)
    {
        prompt_context::request(&control, neutral, version, prompt)
    } else {
        let receipt_service =
            installation
                .as_deref()
                .filter(|_| has_witness)
                .and_then(|verified| {
                    crate::install::hook_receipt_service(
                        verified,
                        &control,
                        &std::env::current_exe().ok()?,
                        version,
                    )
                });
        command_result::request_hook(&control, neutral, version, receipt_service)
    };
    let Some(reply) = reply else { return 0 };
    if let Some(output) = render(client, event, &input, &reply) {
        let _ = writeln!(stdout, "{output}");
        let _ = stdout.flush();
    }
    0
}

#[cfg(test)]
mod tests;

/// Exercise the adapter with a digest from a private native test fixture.
#[cfg(feature = "test-support")]
pub fn replay_paired_hook_fixture(
    control: &std::path::Path,
    input: &Value,
    service_digest: airk_core::identity::Sha256Digest,
) -> Option<String> {
    let event = translate_snake(HookClient::ClaudeCode, input)?;
    let reply = command_result::request_hook(
        control,
        event,
        env!("CARGO_PKG_VERSION"),
        Some(service_digest),
    )?;
    render_claude(input, &reply)
}

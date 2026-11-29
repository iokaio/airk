// SPDX-License-Identifier: Apache-2.0
//! `airkctl hook <client> [event]`: the hook adapter (`docs/arbiter/back-to-rust.md`
//! Phase 2 step 2.4 and Phase 6 step 6.2; contract `airk-core/src/agent_assist/CONTRACT.md`
//! decision A4).
//!
//! The client starts this command for one event and passes the event as JSON on
//! standard input. The adapter translates it into the neutral
//! `airk.agent.hook/1` event, sends one control request to the service, and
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

mod observations;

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
    let tool = || text("tool_name").map(|name| tool_kind(client, &name));
    let event = match input.get("hook_event_name").and_then(Value::as_str)? {
        "SessionStart" => HookEventKind::SessionStart {
            source: start_source(input.get("source").and_then(Value::as_str)),
        },
        "SubagentStart" => HookEventKind::SubagentStart {
            agent_type: text("agent_type"),
        },
        "UserPromptSubmit" => HookEventKind::UserPromptSubmit {
            names: prompt_names(input.get("prompt").and_then(Value::as_str).unwrap_or("")),
        },
        "PreToolUse" => {
            let tool = tool()?;
            HookEventKind::PreToolUse {
                tool,
                paths: tool_paths(tool, input.get("tool_input")),
            }
        }
        "PostToolUse" => {
            let tool = tool()?;
            HookEventKind::PostToolUse {
                tool,
                paths: tool_paths(tool, input.get("tool_input")),
            }
        }
        "PreCompact" => HookEventKind::PreCompact,
        "SessionEnd" => HookEventKind::SessionEnd,
        _ => return None,
    };
    Some(HookEvent {
        schema: HOOK_SCHEMA.into(),
        client,
        session,
        agent: text("agent_id"),
        cwd,
        observations: observations::returned(client, &event, input),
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
    let tool = || text("toolName").map(|name| tool_kind(HookClient::Copilot, &name));
    let kind = match copilot_event(event?)? {
        "SessionStart" => HookEventKind::SessionStart {
            source: start_source(input.get("source").and_then(Value::as_str)),
        },
        "SubagentStart" => HookEventKind::SubagentStart {
            agent_type: text("agentType").or_else(|| text("agentName")),
        },
        "UserPromptSubmit" => HookEventKind::UserPromptSubmit {
            names: prompt_names(input.get("prompt").and_then(Value::as_str).unwrap_or("")),
        },
        "PreToolUse" => {
            let tool = tool()?;
            HookEventKind::PreToolUse {
                tool,
                paths: tool_paths(tool, input.get("toolArgs")),
            }
        }
        "PostToolUse" => {
            let tool = tool()?;
            HookEventKind::PostToolUse {
                tool,
                paths: tool_paths(tool, input.get("toolArgs")),
            }
        }
        "PreCompact" => HookEventKind::PreCompact,
        "SessionEnd" => HookEventKind::SessionEnd,
        _ => return None,
    };
    Some(HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::Copilot,
        session,
        agent: text("agentId"),
        cwd,
        observations: observations::returned(HookClient::Copilot, &kind, input),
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

/// Identifiers and paths in a prompt, never the prompt itself (decision A14): words with a `/`, a
/// `.`, `_`, `::` or an inner capital, at most the event's bound. The service uses them only when
/// `hooks.prompt.useNames` is on.
pub(crate) fn prompt_names(prompt: &str) -> Vec<String> {
    use airk_core::agent_assist::hook::{MAX_PROMPT_NAME_BYTES, MAX_PROMPT_NAMES};
    let mut names: Vec<String> = Vec::new();
    for word in prompt.split(|c: char| c.is_whitespace() || "`'\"()[]{}<>,;!?".contains(c)) {
        let word = word.trim_matches(|c: char| c == '.' || c == ':');
        let inner_capital = word.chars().skip(1).any(char::is_uppercase) && word.chars().any(char::is_lowercase);
        let shaped = word.contains('/') || word.contains('_') || word.contains("::") || word.contains('.') || inner_capital;
        if word.len() < 3 || word.len() > MAX_PROMPT_NAME_BYTES || !shaped || word.contains("://") {
            continue;
        }
        if !names.iter().any(|n| n == word) {
            names.push(word.to_owned());
        }
        if names.len() == MAX_PROMPT_NAMES {
            break;
        }
    }
    names
}

/// The session's settings profile from `AIRK_ASSIST_PROFILE`, when it is a valid name.
pub(crate) fn profile_from_env() -> Option<String> {
    std::env::var(airk_core::agent_assist::settings::PROFILE_ENV)
        .ok()
        .filter(|p| !p.is_empty() && p.len() <= 64 && p.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)))
}

/// Claude Code's output for a reply: the addition as `additionalContext` for the same event, or nothing.
pub(crate) fn render_claude(input: &Value, reply: &HookReply) -> Option<String> {
    let added = reply.add.as_ref().filter(|text| !text.is_empty())?;
    let name = input.get("hook_event_name")?.as_str()?;
    // Claude Code takes additional context from these events only (section 5.8, step 0.1); Codex
    // from the same five (section 5.10).
    if !matches!(
        name,
        "SessionStart" | "SubagentStart" | "UserPromptSubmit" | "PreToolUse" | "PostToolUse"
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
    let Some(control) = control else { return 0 };
    let reply = match crate::service::request(
        &control,
        airk_core::service::ControlMethod::AgentHook { event: neutral },
        version,
    ) {
        Ok(airk_core::service::ControlResponse::AgentHook { reply }) => reply,
        _ => return 0,
    };
    if let Some(output) = render(client, event, &input, &reply) {
        let _ = writeln!(stdout, "{output}");
        let _ = stdout.flush();
    }
    0
}

#[cfg(test)]
mod tests;

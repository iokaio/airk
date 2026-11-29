// SPDX-License-Identifier: Apache-2.0
//! `airkctl hook <client> [event]`: the hook adapter (`docs/arbiter/back-to-rust.md`
//! Phase 2 step 2.4; contract `airk-core/src/agent_assist/CONTRACT.md` decision A4).
//!
//! The client starts this command for one event and passes the event as JSON on
//! standard input. The adapter translates it into the neutral
//! `airk.agent.hook/1` event, sends one control request to the service, and
//! prints what the client expects: Claude Code's `hookSpecificOutput` with
//! `additionalContext`, or nothing. It keeps no state; the session lives in the
//! service. It fails open: any error, an unreachable service, a refusal or a
//! malformed input prints nothing and exits 0, so a session goes on untouched.
use airk_core::agent_assist::hook::{
    HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, HookReply, StartSource, ToolKind,
};
use serde_json::{Value, json};

/// Bytes of client input read; a larger input is not an event AIRK acts on.
const MAX_INPUT_BYTES: usize = 1024 * 1024;

/// Translate one Claude Code hook input into the neutral event. `None` for an event AIRK does not handle.
pub(crate) fn translate_claude(input: &Value) -> Option<HookEvent> {
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let session = text("session_id")?;
    let cwd = text("cwd")?;
    let tool_kind = |name: &str| match name {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => ToolKind::Edit,
        "Read" | "NotebookRead" => ToolKind::Read,
        "Grep" | "Glob" | "LS" => ToolKind::Search,
        _ => ToolKind::Other,
    };
    let paths = || {
        let tool_input = input.get("tool_input");
        ["file_path", "notebook_path", "path"]
            .iter()
            .filter_map(|key| tool_input?.get(*key)?.as_str().map(str::to_owned))
            .take(1)
            .collect::<Vec<_>>()
    };
    let event = match input.get("hook_event_name").and_then(Value::as_str)? {
        "SessionStart" => HookEventKind::SessionStart {
            source: match input.get("source").and_then(Value::as_str) {
                Some("startup") => StartSource::Startup,
                Some("resume") => StartSource::Resume,
                Some("clear") => StartSource::Clear,
                Some("compact") => StartSource::Compact,
                _ => StartSource::Other,
            },
        },
        "SubagentStart" => HookEventKind::SubagentStart {
            agent_type: text("agent_type"),
        },
        "UserPromptSubmit" => HookEventKind::UserPromptSubmit {
            names: prompt_names(input.get("prompt").and_then(Value::as_str).unwrap_or("")),
        },
        "PreToolUse" => HookEventKind::PreToolUse {
            tool: tool_kind(&text("tool_name")?),
            paths: paths(),
        },
        "PostToolUse" => HookEventKind::PostToolUse {
            tool: tool_kind(&text("tool_name")?),
            paths: paths(),
        },
        "PreCompact" => HookEventKind::PreCompact,
        "SessionEnd" => HookEventKind::SessionEnd,
        _ => return None,
    };
    Some(HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::ClaudeCode,
        session,
        agent: text("agent_id"),
        cwd,
        event,
        profile: None,
    })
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
    // Claude Code takes additional context from these events only (section 5.8, step 0.1).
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

/// Run the adapter: read the client's event, ask the service, print. Always exit 0.
pub(crate) fn run(
    client: &str,
    control: Option<std::path::PathBuf>,
    version: &str,
    stdin: &mut dyn std::io::Read,
    stdout: &mut dyn std::io::Write,
) -> u8 {
    use std::io::Read;
    let Some(HookClient::ClaudeCode) = HookClient::parse(client) else {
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
    let Some(mut event) = translate_claude(&input) else {
        return 0;
    };
    event.profile = profile_from_env();
    let Some(control) = control else { return 0 };
    let reply = match crate::service::request(
        &control,
        airk_core::service::ControlMethod::AgentHook { event },
        version,
    ) {
        Ok(airk_core::service::ControlResponse::AgentHook { reply }) => reply,
        _ => return 0,
    };
    if let Some(output) = render_claude(&input, &reply) {
        let _ = writeln!(stdout, "{output}");
        let _ = stdout.flush();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::{render_claude, translate_claude};
    use airk_core::agent_assist::hook::{
        HookEventKind, HookReason, HookReply, StartSource, ToolKind,
    };
    use serde_json::json;

    /// Shapes recorded from Claude Code 2.1.330 (back-to-rust.md section 5.8, probe hooks-r2), with
    /// the paths and identifiers replaced by fictional ones.
    #[test]
    fn claude_code_inputs_translate_to_neutral_events() {
        let start = json!({"session_id": "s-1", "transcript_path": "C:/t.jsonl", "cwd": "D:/work", "hook_event_name": "SessionStart", "source": "compact"});
        let event = translate_claude(&start).unwrap();
        assert_eq!(
            event.event,
            HookEventKind::SessionStart {
                source: StartSource::Compact
            }
        );
        assert_eq!(
            (event.session.as_str(), event.cwd.as_str(), event.agent),
            ("s-1", "D:/work", None)
        );
        let edit = json!({"session_id": "s-1", "cwd": "D:/work", "hook_event_name": "PostToolUse", "tool_name": "Edit",
                          "tool_input": {"file_path": "D:/work/src/a.cs", "old_string": "x", "new_string": "y"},
                          "tool_response": {"filePath": "D:/work/src/a.cs"}, "tool_use_id": "t-1",
                          "agent_id": "a-9", "agent_type": "general-purpose"});
        let event = translate_claude(&edit).unwrap();
        assert_eq!(
            event.event,
            HookEventKind::PostToolUse {
                tool: ToolKind::Edit,
                paths: vec!["D:/work/src/a.cs".into()]
            }
        );
        assert_eq!(event.agent.as_deref(), Some("a-9"));
        let grep = json!({"session_id": "s-1", "cwd": "D:/work", "hook_event_name": "PreToolUse", "tool_name": "Grep", "tool_input": {"pattern": "x"}});
        assert_eq!(
            translate_claude(&grep).unwrap().event,
            HookEventKind::PreToolUse {
                tool: ToolKind::Search,
                paths: vec![]
            }
        );
        assert!(
            translate_claude(&json!({"session_id": "s", "cwd": "D:/w", "hook_event_name": "Stop"}))
                .is_none()
        );
        assert!(
            translate_claude(&json!({"cwd": "D:/w", "hook_event_name": "SessionStart"})).is_none()
        );
    }

    #[test]
    fn only_a_nonempty_addition_on_a_context_event_is_printed() {
        let input = json!({"hook_event_name": "PostToolUse"});
        assert_eq!(
            render_claude(&input, &HookReply::added("Tests that cover a".into())).unwrap(),
            r#"{"hookSpecificOutput":{"additionalContext":"Tests that cover a","hookEventName":"PostToolUse"}}"#
        );
        assert_eq!(
            render_claude(&input, &HookReply::nothing(HookReason::NotIndexed)),
            None
        );
        assert_eq!(
            render_claude(
                &json!({"hook_event_name": "SessionEnd"}),
                &HookReply::added("x".into())
            ),
            None
        );
    }
}

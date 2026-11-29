// SPDX-License-Identifier: Apache-2.0
//! Recorded-input tests for the hook adapters. Each input is a shape a client delivered in a probe
//! (back-to-rust.md sections 5.8 and 5.10), with paths and identifiers replaced by fictional ones.
use super::{patch_paths, render, render_claude, translate, translate_claude};
use airk_core::agent_assist::hook::{
    HookClient, HookEventKind, HookReason, HookReply, StartSource, ToolKind,
};
use serde_json::json;

/// Claude Code 2.1.330, probe hooks-r2.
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
    assert_eq!(event.client, HookClient::ClaudeCode);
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
    assert!(translate_claude(&json!({"cwd": "D:/w", "hook_event_name": "SessionStart"})).is_none());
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

/// Codex 0.171.0, probes codex-hooks-r3 (session, sub-agent and shell events) and codex-hooks-r4
/// (an `apply_patch` edit).
#[test]
fn codex_inputs_translate_to_neutral_events() {
    let codex = |input| translate(HookClient::Codex, None, &input).unwrap();
    let start = codex(
        json!({"session_id": "c-1", "transcript_path": null, "cwd": "C:\\work", "hook_event_name": "SessionStart",
                             "model": "m", "permission_mode": "bypassPermissions", "source": "startup"}),
    );
    assert_eq!(
        start.event,
        HookEventKind::SessionStart {
            source: StartSource::Startup
        }
    );
    assert_eq!(
        (start.client, start.session.as_str(), start.cwd.as_str()),
        (HookClient::Codex, "c-1", "C:\\work")
    );
    let fork = codex(
        json!({"session_id": "c-1", "cwd": "C:\\work", "hook_event_name": "SessionStart", "source": "fork"}),
    );
    assert_eq!(
        fork.event,
        HookEventKind::SessionStart {
            source: StartSource::Other
        }
    );
    let sub = codex(
        json!({"session_id": "c-1", "turn_id": "t-2", "cwd": "C:\\work", "hook_event_name": "SubagentStart",
                           "model": "m", "permission_mode": "bypassPermissions", "agent_id": "c-a", "agent_type": "default"}),
    );
    assert_eq!(
        sub.event,
        HookEventKind::SubagentStart {
            agent_type: Some("default".into())
        }
    );
    assert_eq!(sub.agent.as_deref(), Some("c-a"));
    // A shell command inside the sub-agent: identified, but nothing AIRK reads paths from.
    let shell = codex(
        json!({"session_id": "c-1", "turn_id": "t-2", "agent_id": "c-a", "agent_type": "default", "cwd": "C:\\work",
                             "hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {"command": "Get-Content -LiteralPath .\\notes.txt"},
                             "tool_response": "text", "tool_use_id": "exec-1"}),
    );
    assert_eq!(
        shell.event,
        HookEventKind::PostToolUse {
            tool: ToolKind::Other,
            paths: vec![]
        }
    );
    assert_eq!(shell.agent.as_deref(), Some("c-a"));
    let patch = codex(
        json!({"session_id": "c-1", "cwd": "C:\\work", "hook_event_name": "PostToolUse", "tool_name": "apply_patch",
                             "tool_input": {"command": "*** Begin Patch\n*** Update File: notes.txt\n@@\n It holds nothing of value.\n+Third line.\n*** End Patch"},
                             "tool_use_id": "call-1"}),
    );
    assert_eq!(
        patch.event,
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["notes.txt".into()]
        }
    );
    let spawn = codex(
        json!({"session_id": "c-1", "cwd": "C:\\work", "hook_event_name": "PreToolUse", "tool_name": "collaborationspawn_agent",
                             "tool_input": {"task_name": "probe", "message": "opaque"}}),
    );
    assert_eq!(
        spawn.event,
        HookEventKind::PreToolUse {
            tool: ToolKind::Other,
            paths: vec![]
        }
    );
    let end = codex(
        json!({"session_id": "c-1", "cwd": "C:\\work", "hook_event_name": "SessionEnd", "reason": "other"}),
    );
    assert_eq!(end.event, HookEventKind::SessionEnd);
    assert!(
        translate(
            HookClient::Codex,
            None,
            &json!({"session_id": "c-1", "cwd": "C:\\w", "hook_event_name": "Stop"})
        )
        .is_none()
    );
}

#[test]
fn codex_output_is_hook_specific_context_on_the_context_events() {
    let reply = HookReply::added("Map".into());
    let input = json!({"hook_event_name": "SubagentStart"});
    assert_eq!(
        render(HookClient::Codex, None, &input, &reply).unwrap(),
        r#"{"hookSpecificOutput":{"additionalContext":"Map","hookEventName":"SubagentStart"}}"#
    );
    assert_eq!(
        render(
            HookClient::Codex,
            None,
            &json!({"hook_event_name": "PreCompact"}),
            &reply
        ),
        None
    );
}

/// GitHub Copilot CLI 1.0.117, probes copilot-hooks-r3 and copilot-hooks-r4 (camelCase events from
/// `.github/hooks`, the same format as the user's hook configuration).
#[test]
fn copilot_inputs_translate_to_neutral_events() {
    let copilot = |event, input| translate(HookClient::Copilot, Some(event), &input).unwrap();
    let start = copilot(
        "sessionStart",
        json!({"sessionId": "p-1", "timestamp": 1_795_922_248_749_u64, "cwd": "C:\\work", "source": "new"}),
    );
    assert_eq!(
        start.event,
        HookEventKind::SessionStart {
            source: StartSource::Startup
        }
    );
    assert_eq!(
        (start.client, start.session.as_str(), start.agent),
        (HookClient::Copilot, "p-1", None)
    );
    let sub = copilot(
        "subagentStart",
        json!({"sessionId": "p-1", "timestamp": 1, "cwd": "C:\\work", "transcriptPath": "C:/t.jsonl",
                                             "agentName": "explore", "agentId": "p-a", "agentType": "explore", "parentAgentId": "p-1"}),
    );
    assert_eq!(
        sub.event,
        HookEventKind::SubagentStart {
            agent_type: Some("explore".into())
        }
    );
    assert_eq!(sub.agent.as_deref(), Some("p-a"));
    let view = copilot(
        "postToolUse",
        json!({"sessionId": "p-1", "timestamp": 1, "cwd": "C:\\work", "toolCallId": "call-1",
                                            "toolName": "view", "toolArgs": {"path": "C:\\work\\notes.txt"},
                                            "toolResult": {"resultType": "success", "textResultForLlm": "text"}}),
    );
    assert_eq!(
        view.event,
        HookEventKind::PostToolUse {
            tool: ToolKind::Read,
            paths: vec!["C:\\work\\notes.txt".into()]
        }
    );
    let search = copilot(
        "postToolUse",
        json!({"sessionId": "p-1", "timestamp": 1, "cwd": "C:\\work", "toolName": "rg",
                                              "toolArgs": {"pattern": "synthetic", "paths": ".", "output_mode": "files_with_matches"}}),
    );
    assert_eq!(
        search.event,
        HookEventKind::PostToolUse {
            tool: ToolKind::Search,
            paths: vec![]
        }
    );
    // `apply_patch` passes the patch text itself as `toolArgs`.
    let patch = copilot(
        "postToolUse",
        json!({"sessionId": "p-1", "timestamp": 1, "cwd": "C:\\work", "toolName": "apply_patch",
                                             "toolArgs": "*** Begin Patch\n*** Update File: C:\\work\\notes.txt\n@@\n+Third line.\n*** End Patch\n"}),
    );
    assert_eq!(
        patch.event,
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["C:\\work\\notes.txt".into()]
        }
    );
    let end = copilot(
        "sessionEnd",
        json!({"sessionId": "p-1", "timestamp": 1, "cwd": "C:\\work", "reason": "complete"}),
    );
    assert_eq!(end.event, HookEventKind::SessionEnd);
    // No event name on the command line, or one AIRK does not handle: nothing is sent.
    assert!(
        translate(
            HookClient::Copilot,
            None,
            &json!({"sessionId": "p-1", "cwd": "C:\\w", "source": "new"})
        )
        .is_none()
    );
    assert!(
        translate(
            HookClient::Copilot,
            Some("agentStop"),
            &json!({"sessionId": "p-1", "cwd": "C:\\w"})
        )
        .is_none()
    );
    // Under a Claude Code event name Copilot sends Claude Code's field names.
    let pascal = translate(HookClient::Copilot, None, &json!({"hook_event_name": "PostToolUse", "session_id": "p-1", "cwd": "C:\\w",
                                                           "tool_name": "Edit", "tool_input": {"file_path": "C:\\w\\a.rs"}})).unwrap();
    assert_eq!(
        pascal.event,
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["C:\\w\\a.rs".into()]
        }
    );
    assert_eq!(pascal.client, HookClient::Copilot);
}

#[test]
fn copilot_output_is_plain_additional_context_on_the_context_events() {
    let reply = HookReply::added("Map".into());
    for event in [
        "sessionStart",
        "subagentStart",
        "userPromptSubmitted",
        "postToolUse",
    ] {
        assert_eq!(
            render(HookClient::Copilot, Some(event), &json!({}), &reply).unwrap(),
            r#"{"additionalContext":"Map"}"#
        );
    }
    for event in ["preToolUse", "preCompact", "sessionEnd"] {
        assert_eq!(
            render(HookClient::Copilot, Some(event), &json!({}), &reply),
            None
        );
    }
    assert_eq!(
        render(
            HookClient::Copilot,
            Some("sessionStart"),
            &json!({}),
            &HookReply::nothing(HookReason::NotIndexed)
        ),
        None
    );
}

#[test]
fn patch_paths_name_each_file_once() {
    let patch = "*** Begin Patch\r\n*** Add File: a.rs\r\n+x\r\n*** Update File: b.rs\n*** Move to: c.rs\n*** Delete File: a.rs\n*** End Patch";
    assert_eq!(patch_paths(patch), vec!["a.rs", "b.rs", "c.rs"]);
    assert!(patch_paths("no patch here").is_empty());
}

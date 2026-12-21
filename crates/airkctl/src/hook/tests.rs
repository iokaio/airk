// SPDX-License-Identifier: Apache-2.0
//! Recorded-input tests for the hook adapters. Each input is a shape a client delivered in a probe
//! (back-to-rust.md sections 5.8 and 5.10), with paths and identifiers replaced by fictional ones.
use super::{patch_paths, render, render_claude, translate, translate_claude};
use airk_core::agent_assist::hook::{
    EvidenceSource, HookClient, HookEventKind, HookReason, HookReply, StartSource, ToolKind,
};
use serde_json::json;

#[test]
fn prompt_marker_discards_text_and_accepts_an_older_empty_prompt() {
    let event = translate_claude(&json!({
        "hook_event_name":"UserPromptSubmit", "session_id":"s1", "cwd":"D:/work",
        "prompt":"Fix the timeout in src/net/SocketFactory.cs using sk_live_PaymentId"
    }))
    .unwrap();
    event.validate().unwrap();
    let mut value = serde_json::to_value(event).unwrap();
    assert_eq!(value["event"], json!({"kind":"user_prompt_submit"}));
    for secret in [
        "C:/private/ApiFile.cs",
        "gho_AccountValue",
        "sk_live_PaymentId",
        "xoxp-WorkspaceName",
    ] {
        value["event"]["names"] = json!([secret]);
        let event: airk_core::agent_assist::hook::HookEvent =
            serde_json::from_value(value.clone()).unwrap();
        assert!(event.validate().is_err());
    }
    value["event"] = json!({"kind":"user_prompt_submit"});
    let old: airk_core::agent_assist::hook::HookEvent = serde_json::from_value(value).unwrap();
    old.validate().unwrap();
}

#[test]
fn observed_results_record_returned_bounds_and_no_source_text() {
    let mut event = json!({"session_id":"s","cwd":"D:/work","hook_event_name":"PostToolUse",
        "tool_name":"Read","tool_input":{"file_path":"other","offset":1,"limit":300},
        "tool_response":{"type":"text","file":{"filePath":"seen.rs","content":"abc","startLine":40,"numLines":1,"totalLines":90}}});
    let read = translate_claude(&event).unwrap();
    assert_eq!(
        read.tool_evidence.as_ref().unwrap().source,
        EvidenceSource::ClaudeRead
    );
    let row = &read.observations[0];
    assert_eq!(
        (&*row.path, row.first_line, row.last_line),
        ("seen.rs", Some(40), Some(40))
    );
    assert_eq!(
        row.line_sha256,
        ["ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"]
    );
    assert!(!serde_json::to_string(&read).unwrap().contains("\"abc\""));
    event["tool_response"]["file"]["numLines"] = json!(4);
    assert!(translate_claude(&event).unwrap().observations.is_empty());
    event["tool_name"] = json!("Grep");
    event["tool_input"] = json!({"path":"src"});
    event["tool_response"] = json!({"mode":"content","content":"D:\\work\\tests.rs:17:abc\nambiguous text\nsrc/mod.rs-12 context"});
    let grep = translate_claude(&event).unwrap();
    assert_eq!(
        grep.tool_evidence.as_ref().unwrap().source,
        EvidenceSource::GrepLines
    );
    assert_eq!(grep.observations.len(), 1);
    assert_eq!(
        (
            grep.observations[0].path.as_str(),
            grep.observations[0].first_line
        ),
        (r"D:\work\tests.rs", Some(17))
    );
    assert_eq!(grep.observations[0].line_sha256, row.line_sha256);
    event["tool_response"] = json!({"mode":"files_with_matches","filenames":["test.rs"]});
    let files = translate_claude(&event).unwrap();
    assert_eq!(
        files.tool_evidence.as_ref().unwrap().source,
        EvidenceSource::GrepFiles
    );
    files.validate().unwrap();
    assert!(
        translate_claude(&event).unwrap().observations[0]
            .first_line
            .is_none()
    );
    event["tool_response"]["is_error"] = json!(true);
    assert!(translate_claude(&event).unwrap().observations.is_empty());
    event["tool_name"] = json!("Glob");
    event["tool_response"] = json!({"filenames":["test.rs"]});
    let glob = translate_claude(&event).unwrap();
    assert_eq!(
        glob.tool_evidence.as_ref().unwrap().source,
        EvidenceSource::Glob
    );
    glob.validate().unwrap();
    event["hook_event_name"] = json!("PreToolUse");
    assert!(translate_claude(&event).unwrap().observations.is_empty());
}

#[test]
fn airk_envelopes_preserve_only_qualified_result_ranges() {
    let token = format!("airk-r1:{}:2:{}", "01".repeat(16), "02".repeat(32));
    let index = format!("idx_{}", "03".repeat(16));
    let mut body = json!({
        "publication":{"token":token},
        "read_scope":{"index_ids":[index]},
        "hits":[{"truncated":false,"text":"visible bytes\n","citation":{
            "path":"src/work.rs", "start_line":5, "end_line":5, "content_hash":"ab".repeat(32),
            "location":{"Lines":{"start":5,"end":5}}
        }}]
    });
    let capture = |body: &serde_json::Value| {
        json!({
            "stdout":json!({"structuredContent": body}).to_string(),
            "stderr":"", "isImage":false, "interrupted":false,
        })
    };
    let mut input = json!({
        "session_id":"s", "cwd":"D:/work", "hook_event_name":"PostToolUse",
        "tool_name":"Bash", "tool_input":{"command":"rk --output json tools call search_passages --index test"},
        "tool_response":capture(&body),
    });
    let search = translate_claude(&input).unwrap();
    search.validate().unwrap();
    let result = search.tool_evidence.as_ref().unwrap();
    assert_eq!(result.source, EvidenceSource::AirkSearch);
    let witness = &result.indexed[0];
    assert_eq!(witness.observation.path, "src/work.rs");
    assert_eq!(witness.observation.first_line, Some(5));
    assert_eq!(witness.revision.publication.to_string(), token);
    assert_eq!(witness.revision.index.to_string(), index);
    assert!(
        !serde_json::to_string(&search)
            .unwrap()
            .contains("visible bytes")
    );

    // These names are deliberately rejected by the foreground CLI classifier.
    for retired in ["airkctl", "airksvc"] {
        input["tool_input"]["command"] = json!(format!(
            "{retired} --output json tools call search_passages --index test"
        ));
        assert!(translate_claude(&input).unwrap().tool_evidence.is_none());
    }

    body["read"] = json!({"status":"content","publication":{"ref":"publication"}});
    input["tool_input"]["command"] = json!(
        "airk tools call read_indexed_range --output json --index test --args '{\"path\":\"src/work.rs\"}'"
    );
    input["tool_response"] = capture(&body);
    let read = translate_claude(&input).unwrap();
    read.validate().unwrap();
    assert_eq!(read.tool_evidence.unwrap().source, EvidenceSource::AirkRead);

    for (path, value) in [
        ("/hits/0/truncated", json!(true)),
        ("/hits/0/citation/content_hash", json!("unverified")),
        ("/hits/0/citation/end_line", json!(6)),
        ("/read_scope/index_ids", json!([])),
        ("/read/publication/ref", json!("another-publication")),
    ] {
        let mut invalid = body.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        input["tool_response"] = capture(&invalid);
        assert!(
            translate_claude(&input).unwrap().tool_evidence.is_none(),
            "{path}"
        );
    }

    input["tool_response"] = capture(&body);
    input["tool_input"]["command"] =
        json!("airk --output json tools call read_indexed_range | other");
    assert!(translate_claude(&input).unwrap().tool_evidence.is_none());
}

#[test]
fn public_mcp_code_tools_select_paths_without_observed_lines() {
    let revision = format!("airk-r1:{}:2:{}", "01".repeat(16), "02".repeat(32));
    let index = format!("idx_{}", "03".repeat(16));
    let root = format!("src_{}", "04".repeat(16));
    // Find names each row's own index, folder and publication; its folder path
    // is the one the hook compares, not the published spelling.
    let find = json!({"schema":"airk.agent.find/2", "result":{"op":"search", "output":{"results":[
        {"at":{"index_id":index, "source_root_id":root, "path":"src/work.rs"},
         "path":"elsewhere/src/work.rs", "revision":revision},
        {"at":{"index_id":index, "source_root_id":root, "path":"../escape.rs"},
         "path":"escape.rs", "revision":revision}]}}});
    let related = json!({"schema":"airk.agent.related/1", "outcome":"found", "revision":revision,
        "read_scope":{"index_ids":[index]},
        "locations":[{"path":"src/work.rs","line":5,"live":"current"}]});
    for (tool, body, folder) in [
        ("find_code", find, Some(root.clone())),
        ("airk_related_code", related, None),
    ] {
        let mut input = json!({
            "session_id":"s", "cwd":"D:/work", "hook_event_name":"PostToolUse",
            "tool_name":format!("mcp__airk__{tool}"), "tool_response":[{"type":"text","text":body.to_string()}],
        });
        let event = translate_claude(&input).unwrap();
        event.validate().unwrap();
        let evidence = event.tool_evidence.unwrap();
        assert_eq!(evidence.source, EvidenceSource::AirkLocations);
        assert_eq!(evidence.indexed.len(), 1);
        assert_eq!(evidence.indexed[0].observation.path, "src/work.rs");
        assert_eq!(
            evidence.indexed[0]
                .revision
                .source_root
                .map(|root| root.to_string()),
            folder
        );
        assert!(evidence.indexed[0].observation.first_line.is_none());
        assert!(evidence.indexed[0].revision.content_hash.is_none());
        input["tool_name"] = json!("mcp__airk__search_passages");
        assert!(translate_claude(&input).unwrap().tool_evidence.is_none());
    }
}

#[test]
fn claude_read_drops_only_the_virtual_line_after_the_final_newline() {
    let mut event = json!({
        "session_id":"s", "cwd":"D:/work", "hook_event_name":"PostToolUse", "tool_name":"Read",
        "tool_response":{"type":"text","file":{
            "filePath":"seen.md", "content":"visible\n\n", "startLine":8, "numLines":3, "totalLines":10
        }}
    });
    let read = translate_claude(&event).unwrap();
    let row = &read.observations[0];
    assert_eq!((row.first_line, row.last_line), (Some(8), Some(9)));
    assert_eq!(row.line_sha256.len(), 2);
    assert_eq!(
        row.line_sha256[1],
        airk_core::agent_assist::hook::line_sha256("")
    );

    event["tool_response"]["file"]["totalLines"] = json!(12);
    let read = translate_claude(&event).unwrap();
    assert_eq!(read.observations[0].last_line, Some(10));
}

#[test]
fn copilot_file_result_is_weak_and_failure_provides_no_observation() {
    let mut input = json!({"sessionId":"s","cwd":"D:/w","toolName":"rg","toolArgs":{"paths":".","output_mode":"files_with_matches"},
        "toolResult":{"resultType":"success","textResultForLlm":".\\notes.txt"}});
    let post = |input: &serde_json::Value| {
        translate(HookClient::Copilot, Some("postToolUse"), input).unwrap()
    };
    let seen = post(&input);
    assert_eq!(seen.observations.len(), 1);
    assert_eq!(
        (&*seen.observations[0].path, seen.observations[0].first_line),
        (r".\notes.txt", None)
    );
    input["toolResult"]["resultType"] = json!("failure");
    assert!(post(&input).observations.is_empty());
}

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

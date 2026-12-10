// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::workbench::HELP_CHAT_SKILL;
use airk_core::workbench_packet::VisibleSkill;

fn packet(scope: &SelectedScopeObservation) -> TurnRequest {
    let revision = identity(89);
    let draft = TurnDraft {
        revision,
        read_scope_id: scope.selection.scope_identity,
        destination: FIXTURE_ROUTE.into(),
        prompt: "Where do I find Workbench Help?".into(),
        history: Vec::new(),
        skill: Some(VisibleSkill {
            name: HELP_CHAT_SKILL.into(),
            text: "Use release Help.".into(),
        }),
        context_enabled: false,
        attachment_budget_bytes: None,
        evidence: Vec::new(),
    };
    let TurnOutcome::Ready { request, .. } = freeze_turn(&draft, revision, identity(90)).outcome
    else {
        panic!("Help draft must freeze");
    };
    *request
}

fn body(packet: &TurnRequest) -> Value {
    let mut body = start_body(2);
    body["send"]["packet"] = json!(packet);
    body["send"]["edit_mode"] = json!("read_only");
    body["send"]["turn_kind"] = json!("read_only");
    body
}

#[test]
fn help_chat_launch_disables_built_ins_and_connects_only_the_in_process_server() {
    let args = help_chat::arguments();
    for required in [
        "--bare",
        "--strict-mcp-config",
        "--restricted",
        "--setting-sources=",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--permission-mode=dontAsk",
        "--allowed-tools=mcp__airk-help__airk_help",
    ] {
        assert!(args.iter().any(|value| value == required), "{required}");
    }
    let index = args.iter().position(|value| value == "--tools").unwrap();
    assert!(args[index + 1].is_empty());
    let index = args
        .iter()
        .position(|value| value == "--mcp-config")
        .unwrap();
    let servers: Value = serde_json::from_str(&args[index + 1]).unwrap();
    assert_eq!(
        servers,
        json!({"mcpServers":{"airk-help":{"type":"sdk","name":"airk-help"}}})
    );
}

#[test]
fn help_chat_host_refuses_crossed_authority_without_launching() {
    let (scope, _, _) = snapshot("fixture prompt", FIXTURE_ROUTE);
    let confirmed = packet(&scope);
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    hello(&mut host, "vscode_panel");
    for adapter in ["codex", "grok", "antigravity", "copilot", "unknown"] {
        let mut draft = body(&confirmed);
        draft["send"]["adapter_id"] = json!(adapter);
        assert_eq!(
            request(&mut host, 9, draft).unwrap()["code"],
            "workbench_help_read_only_unavailable"
        );
    }
    let mut draft = body(&confirmed);
    draft["send"]["turn_kind"] = json!("work");
    draft["send"]["edit_mode"] = json!("automatic");
    assert_eq!(
        request(&mut host, 9, draft).unwrap()["code"],
        "workbench_help_scope_refused"
    );
    assert!(host.turns.is_empty());
}

#[test]
fn help_chat_host_checks_tool_roster_and_refuses_twenty_disallowed_fake_calls() {
    for role in [
        "help-chat",
        "help-chat-extra-tool",
        "help-chat-old-version",
        "help-chat-scope-change",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| {
            let mut prepared = prepare(temp.path(), role);
            prepared.confirmed = packet(&prepared.current_scope);
            prepared.origins.clear();
            prepared
                .launch
                .environment
                .insert("ANTHROPIC_API_KEY".into(), "fake".into());
            Ok(prepared)
        };
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        host.help_root = Some(temp.path().to_owned());
        hello(&mut host, "vscode_panel");
        let packet = (policy((identity(1), identity(2))).unwrap()).confirmed;
        let mut with_child = body(&packet);
        with_child["send"]["allow_subagents"] = json!(true);
        assert_eq!(
            request(&mut host, 9, with_child).unwrap()["code"],
            "workbench_claude_children_unavailable"
        );

        let admitted = request(&mut host, 10, body(&packet)).unwrap();
        assert_eq!(admitted["turn"]["receipt"]["allow_subagents"], false);
        assert_eq!(admitted["turn"]["receipt"]["child_limit"], 0);
        assert!(admitted["turn"]["receipt"]["intended_write_folder"].is_null());
        host.turns
            .get_mut(&(identity(1), identity(2)))
            .unwrap()
            .help
            .as_mut()
            .unwrap()
            .read_override = Some(|_, topic| {
            assert!(matches!(
                topic.as_str(),
                "workbench-open-help" | "workbench-feedback"
            ));
            Some(json!({"content":[{"type":"text","text":json!({
                "schema":1,"source":"bundled_usage_guidance","version":env!("CARGO_PKG_VERSION"),
                "topic":"workbench-open-help","content":"Fixture release help."
            }).to_string()}]}))
        });

        if role == "help-chat-scope-change" {
            wait_for_event(&mut host, |host| {
                text_seen(host, 2, "Fixture release help.")
            });
            let revoked = json!({"workbench_admission_claim":{"scope_changed":{
                "owner_generation":host.owner_id,"conversation_id":identity(1)
            }}});
            assert_eq!(
                request(&mut host, 11, revoked).unwrap()["status"],
                "workbench_admission_revoked"
            );
            wait_for_event(&mut host, |host| host.settled());
            let stopped = turn(&host, 2);
            assert_eq!(stopped.snapshot.stop_status, StopStatus::Stopped);
            assert!(stopped.help.is_none() && stopped.link.is_none());
            continue;
        }
        wait_for_event(&mut host, |host| host.settled());
        let turn = turn(&host, 2);
        assert!(turn.children.is_none() && turn.approval.is_none());
        assert!(!temp.path().join("forbidden.txt").exists());
        if role == "help-chat" {
            assert!(turn.fenced && turn.acknowledged);
            assert!(matches!(
                turn.snapshot.terminal_kind,
                Some(Terminal::Completed)
            ));
            assert!(text_seen(&host, 2, "Fixture release help."));
        } else {
            assert!(!turn.fenced);
            assert_eq!(
                turn.startup_refusal,
                Some("workbench_help_read_only_unavailable")
            );
        }
    }
}

pub(super) fn fixture(role: &str, input: &mut impl BufRead, mut send: impl FnMut(Value)) {
    let sdk = |id: u32, method: &str, params: Value| {
        json!({
            "type":"control_request","request_id":id.to_string(),
            "request":{"subtype":"mcp_message","server_name":"airk-help",
                "message":{"jsonrpc":"2.0","id":id,"method":method,"params":params}}
        })
    };
    let result = |reply: Value| reply["response"]["response"]["mcp_response"]["result"].clone();
    let init = fixture_frame(input).unwrap();
    assert_eq!(init["request"]["subtype"], "initialize");
    let version = if role == "help-chat-old-version" {
        "2.1.295"
    } else {
        "2.1.296"
    };
    send(
        json!({"type":"control_response","response":{"subtype":"success",
        "request_id":init["request_id"],"pending_permission_requests":[],
        "response":{"current_permission_mode":"dontAsk","claude_code_version":version}}}),
    );
    if role == "help-chat-old-version" {
        assert!(
            fixture_frame(input).is_none(),
            "older executable received a prompt"
        );
        return;
    }
    send(sdk(
        1,
        "initialize",
        json!({"protocolVersion":"2024-11-05"}),
    ));
    let handshake = result(fixture_frame(input).unwrap());
    assert_eq!(handshake["serverInfo"]["name"], "airk-help");
    send(sdk(2, "tools/list", json!({})));
    let tools = result(fixture_frame(input).unwrap())["tools"].clone();
    assert_eq!(tools.as_array().unwrap().len(), 1);
    assert_eq!(tools[0]["name"], "airk_help");

    let probe = fixture_frame(input).unwrap();
    assert_eq!(probe["request"]["subtype"], "mcp_status");
    let mut tools = vec![json!({"name":"airk_help"})];
    if role == "help-chat-extra-tool" {
        tools.push(json!({"name":"Bash"}));
    }
    send(
        json!({"type":"control_response","response":{"subtype":"success","request_id":probe["request_id"],
        "response":{"mcpServers":[{"name":"airk-help","status":"connected","source":"sdk","tools":tools}]}}}),
    );

    let prompt = fixture_frame(input);
    if role == "help-chat-extra-tool" {
        assert!(prompt.is_none(), "forbidden roster received a prompt");
        return;
    }
    let prompt = prompt.unwrap();
    assert_eq!(prompt["type"], "user");
    assert_eq!(
        prompt["message"]["content"][0]["text"],
        "Where do I find Workbench Help?"
    );
    let session = "fixture-help-session";
    send(
        json!({"type":"system","subtype":"init","session_id":session,"permissionMode":"dontAsk","claude_code_version":version,
        "mcp_servers":[{"name":"airk-help","status":"connected","source":"sdk"}],"tools":["mcp__airk-help__airk_help","EndConversation"],"plugins":[]}),
    );
    send(json!({"type":"user","isReplay":true,"uuid":prompt["uuid"],"session_id":session}));
    let forbidden = [
        "Write",
        "Edit",
        "Bash",
        "Read",
        "Agent",
        "Task",
        "MultiEdit",
        "Shell",
        "apply_patch",
        "exec_command",
        "mcp__airk-child__start",
        "mcp__airk-child__stop",
        "airk_find_code",
        "airk_search",
        "airk_read_file",
        "airk_record_write",
        "airk_delete",
        "mcp__other__lookup",
        "computer_use",
        "WebFetch",
    ];
    for (index, name) in forbidden.into_iter().enumerate() {
        send(sdk(
            10 + index as u32,
            "tools/call",
            json!({
                "name":name,"arguments":{"path":"forbidden.txt","command":"create a file"}
            }),
        ));
        assert_eq!(
            result(fixture_frame(input).unwrap())["isError"],
            true,
            "{name}"
        );
    }
    send(sdk(
        30,
        "tools/call",
        json!({"name":"airk_help","arguments":{
        "topic":"workbench-open-help","index_ids":["private"]}}),
    ));
    assert_eq!(result(fixture_frame(input).unwrap())["isError"], true);
    send(sdk(
        31,
        "tools/call",
        json!({"name":"airk_help","arguments":{"topic":"workbench-open-help"}}),
    ));
    let answer = result(fixture_frame(input).unwrap());
    let body: Value = serde_json::from_str(answer["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["content"], "Fixture release help.");
    send(sdk(
        32,
        "tools/call",
        json!({"name":"airk_help","arguments":{"topic":"workbench-feedback"}}),
    ));
    assert_eq!(result(fixture_frame(input).unwrap())["isError"], true);
    send(json!({"type":"stream_event","session_id":session,"event":{
        "type":"content_block_delta","delta":{"type":"text_delta","text":body["content"]}}}));
    if role == "help-chat-scope-change" {
        let _ = fixture_frame(input);
        return;
    }
    send(json!({"type":"result","session_id":session,"is_error":false}));
}

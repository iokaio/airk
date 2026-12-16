// SPDX-License-Identifier: Apache-2.0
//! Exercises ACP candidate transports through the real private Windows job.
use super::*;

#[test]
fn vendor_modes_admit_only_fresh_full_access_work() {
    for adapter in ["grok", "agy"] {
        assert_eq!(
            check_route(
                adapter,
                &History::Fresh,
                TurnKind::Work,
                EditMode::FullAccess
            ),
            Ok(())
        );
        assert!(!acp::children_available(adapter));
        for (turn, mode) in [
            (TurnKind::ReadOnly, EditMode::FullAccess),
            (TurnKind::Work, EditMode::Automatic),
            (TurnKind::Work, EditMode::AskBeforeEditing),
            (TurnKind::ReadOnly, EditMode::ReadOnly),
        ] {
            assert_eq!(
                check_route(adapter, &History::Fresh, turn, mode),
                Err("workbench_edit_mode_unavailable"),
                "{adapter}"
            );
        }
    }
}

fn pending_startup(root: &Path, client: acp::Client, adapter: &str, now: Instant) -> Turn {
    let mut prepared = prepare(root, "not-launched");
    prepared.launch.acp = Some(client);
    let mut body = start_body(2);
    body["send"]["adapter_id"] = json!(adapter);
    body["send"]["edit_mode"] = json!("full_access");
    let input = serde_json::from_value(body["send"].take()).unwrap();
    Turn::admit(identity(1), input, prepared, now).unwrap()
}

#[test]
fn acp_startup_budget_uses_the_admission_clock_and_adapter() {
    let root = tempfile::tempdir().unwrap();
    let admitted = Instant::now();
    for (client, adapter, seconds) in [
        (acp::Client::Copilot, "copilot", 15),
        (acp::Client::Grok, "grok", 15),
        (acp::Client::Antigravity, "agy", 45),
    ] {
        let mut turn = pending_startup(root.path(), client, adapter, admitted);
        turn.changed();
        let from_admission = turn.cursor();
        let deadline = admitted + Duration::from_secs(seconds);
        assert_eq!(turn.ack_deadline, deadline);
        assert!(!turn.acp_startup_expired(deadline - Duration::from_millis(1)));
        assert!(turn.acp_startup_expired(deadline));

        turn.tick(deadline, &mut Vec::new());
        assert_eq!(turn.snapshot.phase, Phase::Terminal);
        assert_eq!(turn.snapshot.stop_status, StopStatus::Stopped);
        assert!(!turn.fenced);
        assert!(turn.link.is_none());
        if client == acp::Client::Antigravity {
            assert!(matches!(
                turn.snapshot.terminal_kind,
                Some(Terminal::Refused)
            ));
            assert!(turn.children.is_none());
            assert!(turn.child_job.is_none());
            assert!(turn.drain_deadline.is_none());

            let retained = turn.read(None).unwrap();
            assert_eq!(retained["status"], "turn_read");
            let snapshot = &retained["turn"];
            assert_eq!(snapshot["phase"], "terminal");
            assert_eq!(snapshot["stop_status"], "stopped");
            assert_eq!(snapshot["terminal_kind"], "refused");
            assert!(snapshot["vendor_turn_id"].is_null());
            let failure = &snapshot["agent_failure"];
            assert_eq!(failure["code"], "workbench_antigravity_startup_timeout");
            assert_eq!(failure["reason"], "agent_error");
            assert_eq!(
                failure["message"],
                concat!(
                    "Antigravity did not finish starting within 45 seconds. ",
                    "Workbench did not send your message. ",
                    "Run agy in the working folder to check startup, then preview and send again."
                )
            );
            let recovery = failure["recovery"].as_str().unwrap();
            let folder = recovery
                .strip_prefix("Run \"agy\" in ")
                .and_then(|rest| {
                    rest.strip_suffix(
                        ". Review any startup prompt or error in that terminal before retrying.",
                    )
                })
                .expect("the Decision 81 terminal recovery guidance");
            assert!(!folder.is_empty());
            let stream = turn.read(Some(from_admission)).unwrap();
            assert!(stream["events"].as_array().unwrap().iter().any(|row| {
                row["kind"] == "output"
                    && row["text"].as_str().is_some_and(|text| {
                        text.contains("within 45 seconds")
                            && text.contains("did not send your message")
                            && text.contains("Run agy in the working folder")
                    })
            }));
        } else {
            assert!(matches!(
                turn.snapshot.terminal_kind,
                Some(Terminal::Failed)
            ));
            let failure = turn.snapshot.agent_failure.as_ref().unwrap();
            assert!(failure.message.contains("did not get ready"));
            assert!(failure.message.contains("did not send your message"));
        }
    }
}

#[test]
fn antigravity_ready_before_deadline_ends_the_startup_budget() {
    let root = tempfile::tempdir().unwrap();
    let admitted = Instant::now();
    let mut turn = pending_startup(root.path(), acp::Client::Antigravity, "agy", admitted);
    assert!(matches!(
        turn.acp.as_mut().unwrap().update(
            &json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}),
            EditMode::FullAccess,
            root.path(),
        ),
        acp::Update::Send(_)
    ));
    let reply_at = admitted + Duration::from_secs(44);
    assert!(!turn.acp_startup_expired(reply_at));
    // Drive the correlated reply without launching a vendor or waiting on wall time.
    turn.vendor_acp(
        &json!({"jsonrpc":"2.0","id":2,"result":{
            "sessionId":"fixture-accepted",
            "_meta":{"antigravity":{"tier":{"id":"fixture-signed-in"}}}
        }}),
        reply_at,
        &mut Vec::new(),
    );
    assert_eq!(
        turn.snapshot.vendor_session_id.as_deref(),
        Some("fixture-accepted")
    );
    assert!(turn.fenced);
    assert_eq!(turn.ack_deadline, admitted + Duration::from_secs(45));
    assert!(!turn.acp_startup_expired(admitted + Duration::from_secs(45)));
}

#[test]
fn antigravity_tool_activity_acknowledges_but_does_not_finish_the_prompt() {
    let root = tempfile::tempdir().unwrap();
    let admitted = Instant::now();
    for kind in ["tool_call", "tool_call_update"] {
        let mut turn = pending_startup(root.path(), acp::Client::Antigravity, "agy", admitted);
        let mode = EditMode::FullAccess;
        let acp = turn.acp.as_mut().unwrap();
        assert!(matches!(
            acp.update(
                &json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}),
                mode,
                root.path(),
            ),
            acp::Update::Send(_)
        ));
        assert!(matches!(
            acp.update(
                &json!({"jsonrpc":"2.0","id":2,"result":{
                    "sessionId":"fixture-session",
                    "_meta":{"antigravity":{"tier":{"id":"fixture-signed-in"}}}
                }}),
                mode,
                root.path(),
            ),
            acp::Update::Ready(_)
        ));
        let prompt = acp
            .prompt("fixture-session", vec!["Read the fixture".into()])
            .unwrap();
        assert_eq!(prompt["id"], 4);
        let progress = |session, tool| {
            json!({"jsonrpc":"2.0","method":"session/update","params":{
                "sessionId":session,"update":{
                    "sessionUpdate":kind,"toolCallId":tool,"title":"Read the fixture","status":"in_progress"
                }
            }})
        };
        let observed_at = admitted + Duration::from_secs(2);
        let mut outcomes = Vec::new();
        turn.fenced = true;
        turn.prepared = None;
        turn.vendor_acp(
            &progress("foreign-session", "call-1"),
            observed_at,
            &mut outcomes,
        );
        turn.vendor_acp(&progress("fixture-session", ""), observed_at, &mut outcomes);
        assert!(!turn.acknowledged);
        turn.vendor_acp(
            &progress("fixture-session", "call-1"),
            observed_at,
            &mut outcomes,
        );
        assert!(turn.acknowledged);
        assert_eq!(turn.snapshot.phase, Phase::Acknowledged);
        assert!(turn.snapshot.terminal_kind.is_none());

        let completion_at = admitted + Duration::from_secs(18);
        turn.vendor_acp(
            &json!({"jsonrpc":"2.0","id":99,"result":{"stopReason":"end_turn"}}),
            completion_at,
            &mut outcomes,
        );
        assert!(turn.snapshot.terminal_kind.is_none());
        turn.vendor_acp(
            &json!({"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}),
            completion_at,
            &mut outcomes,
        );
        assert!(matches!(
            turn.snapshot.terminal_kind,
            Some(Terminal::Completed)
        ));
    }
}

fn candidate(host: &mut Host<'_>, root: &Path, client: acp::Client, scenario: &str) {
    let interpreter = PathBuf::from(
        std::env::var_os("AIRK_WORKBENCH_PROBE_PYTHON").expect("audited Python path"),
    );
    assert!(interpreter.is_absolute() && interpreter.is_file());
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/dev/workbench-probes/fake_client.py")
        .canonicalize()
        .unwrap();
    let mut prepared = prepare(root, scenario);
    prepared.launch.executable = interpreter;
    prepared.launch.acp = Some(client);
    prepared.launch.content = claude::turn_content(&prepared.confirmed);
    prepared.launch.environment.remove(FIXTURE_ROLE);
    prepared
        .launch
        .environment
        .insert("PYTHONIOENCODING".into(), "utf-8".into());
    prepared.launch.fixture_args = Some(vec![
        "-B".into(),
        script.to_str().unwrap().into(),
        "--fixture-acp".into(),
        scenario.into(),
    ]);
    let mut body = start_body(2);
    let identity_id = match client {
        acp::Client::Grok => "grok",
        acp::Client::Antigravity => "agy",
        acp::Client::Copilot => "copilot",
    };
    body["send"]["adapter_id"] = json!(identity_id);
    let input = serde_json::from_value(body["send"].take()).unwrap();
    // Test the candidate transport without opening its unqualified production admission gate.
    host.turns.insert(
        (identity(1), identity(2)),
        Turn::admit(host.owner_id, input, prepared, Instant::now()).unwrap(),
    );
}

#[test]
#[ignore = "requires an audited local Python path for the deterministic client"]
fn vendor_approval_requires_human_and_replays_no_vendor_answer() {
    for scenario in ["agy-approval", "agy-repeat", "agy-redact"] {
        let root = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Err(BINDING_MISMATCH);
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        candidate(&mut host, root.path(), acp::Client::Antigravity, scenario);
        wait_for_event(&mut host, |host| turn(host, 2).approval.is_some());
        let approved = turn(&host, 2);
        assert!(text_seen(
            &host,
            2,
            std::str::from_utf8(
                snapshot("fixture prompt", FIXTURE_ROUTE)
                    .2
                    .attachment_bytes()
            )
            .unwrap()
        ));
        assert!(!text_seen(&host, 2, "denial observed"));
        assert_eq!(
            approved.snapshot.vendor_session_id.as_deref(),
            Some("fixture-vendor-session")
        );
        let permission = approved.approval.as_ref().unwrap().id;
        let request_event = approved
            .events
            .iter()
            .find(|(_, event)| event["kind"] == "permission_request")
            .unwrap();
        let (question, deny_label) = if scenario == "agy-redact" {
            assert!(
                !approved
                    .read(None)
                    .unwrap()
                    .to_string()
                    .contains("prompt-secret")
            );
            assert!(
                !approved
                    .read(None)
                    .unwrap()
                    .to_string()
                    .contains("label-secret")
            );
            (
                "Visit https://provider.example/login, then retry. SessionId: [redacted]",
                "Use the password manager, then retry. COOKIE=[redacted]",
            )
        } else {
            ("May I update the fixture?", "Keep the file as it is")
        };
        assert_eq!(request_event.1["action"], question);
        assert_eq!(
            request_event.1["options"],
            json!([
                {"choice_id":"deny","label":deny_label},
                {"choice_id":"allow","label":"Approve this change"},
            ])
        );
        let row = recording::permission_decision(&request_event.1).unwrap();
        assert_eq!(
            serde_json::to_value(row.decision).unwrap(),
            json!({
                "stage":"prompt", "text":question,
                "choices":["deny","allow"],
                "labels":[deny_label,"Approve this change"],
            })
        );
        assert!(
            request(
                &mut host,
                10,
                json!({"decide_permission":{
                    "conversation_id":identity(1),"click_id":identity(2),
                    "permission_id":permission,"choice_id":"deny"
                }})
            )
            .is_none()
        );
        wait_for_event(&mut host, |host| host.settled());
        assert!(text_seen(&host, 2, "denial observed"));
        let observed = turn(&host, 2);
        assert_eq!(observed.snapshot.stop_status, StopStatus::Stopped);
        assert_eq!(
            observed.snapshot.phase,
            if scenario == "agy-repeat" {
                Phase::Uncertain
            } else {
                Phase::Terminal
            }
        );
        assert_eq!(
            observed
                .events
                .iter()
                .filter(|(_, event)| event["kind"] == "permission_request")
                .count(),
            1
        );
        assert_eq!(
            host.outcomes.last().unwrap()["outcome"]["status"],
            "permission_relayed"
        );
        let resolution = observed
            .events
            .iter()
            .find(|(_, event)| event["kind"] == "permission_resolved")
            .unwrap();
        let row = recording::permission_decision(&resolution.1).unwrap();
        assert_eq!(
            serde_json::to_value(row.decision).unwrap(),
            json!({
                "stage":"resolved","answer":"deny","outcome":"answered",
            })
        );
    }
}

#[test]
#[ignore = "requires an audited local Python path for the deterministic client"]
fn vendor_shutdown_drains_the_acp_tree_with_permission_pending() {
    let root = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Err(BINDING_MISMATCH);
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    candidate(&mut host, root.path(), acp::Client::Antigravity, "agy-stop");
    wait_for_event(&mut host, |host| {
        turn(host, 2).approval.is_some()
            && turn(host, 2).events.iter().any(|(_, event)| {
                event["text"]
                    .as_str()
                    .is_some_and(|text| text.starts_with("fixture-tree:"))
            })
    });
    let handles = native_handles(native_members(&host, 2));
    assert_eq!(
        request(&mut host, 11, stop_body(2)).unwrap()["status"],
        "turn"
    );
    wait_for_event(&mut host, |host| host.settled());
    require_handles_signalled(&handles, 1);
    let stopped = turn(&host, 2);
    assert_eq!(stopped.snapshot.stop_status, StopStatus::Stopped);
    assert!(stopped.approval.is_none());
    let (_, resolution) = stopped
        .events
        .iter()
        .find(|(_, event)| event["kind"] == "permission_resolved")
        .expect("Stop retires the offered permission");
    assert!(resolution.get("choice_id").is_none());
    let recorded = recording::permission_decision(resolution).unwrap();
    assert_eq!(
        serde_json::to_value(recorded.decision).unwrap(),
        json!({
            "stage":"resolved","answer":null,"outcome":"expired",
        })
    );
}

#[test]
#[ignore = "requires an audited local Python path for the deterministic client"]
fn vendor_feedback_captures_bounded_startup_diagnostics_and_silent_exit() {
    for (scenario, reason, message, recovery) in [
        (
            "feedback-trust",
            FailureReason::FolderTrust,
            "Confirm folder trust",
            "Yes, and remember this folder for future sessions",
        ),
        (
            "feedback-configuration",
            FailureReason::Configuration,
            "Invalid configuration in settings.json",
            "copilot config",
        ),
        (
            "feedback-usage",
            FailureReason::UsageLimit,
            "Usage limit reached",
            "copilot, then /usage",
        ),
        (
            "feedback-credential",
            FailureReason::SignIn,
            "Authentication failed: device code [redacted]",
            "copilot login",
        ),
        (
            "feedback-short-secret",
            FailureReason::AgentError,
            "token: [redacted]",
            "Review any startup prompt",
        ),
        (
            "feedback-empty",
            FailureReason::ExitWithoutDiagnostic,
            "The agent stopped responding without a diagnostic.",
            "Review any startup prompt",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Err(BINDING_MISMATCH);
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        candidate(&mut host, root.path(), acp::Client::Copilot, scenario);
        wait_for_event(&mut host, |host| host.settled());
        let observed = turn(&host, 2);
        assert!(!observed.fenced && !observed.acknowledged, "{scenario}");
        let feedback = observed.snapshot.agent_failure.as_ref().unwrap();
        assert_eq!(feedback.reason, reason, "{scenario}");
        assert_eq!(feedback.message, message, "{scenario}");
        assert!(
            feedback.recovery.contains(recovery),
            "{scenario}: {feedback:?}"
        );
        let browser_or_console = observed.read(None).unwrap().to_string();
        assert!(!browser_or_console.contains("ABCD-EFGH"));
        assert!(!browser_or_console.contains("abc123"));
    }
}

#[test]
#[ignore = "requires an audited local Python path for the deterministic client"]
fn vendor_signed_out_and_unverified_grok_never_release_the_packet() {
    for (client, scenario, hint) in [
        (
            acp::Client::Grok,
            "auth-required",
            Some(super::super::super::grok::SIGN_IN),
        ),
        (
            acp::Client::Antigravity,
            "auth-required",
            Some(super::super::super::antigravity::SIGN_IN),
        ),
        (acp::Client::Grok, "grok-unverified", None),
    ] {
        let root = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Err(BINDING_MISMATCH);
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        candidate(&mut host, root.path(), client, scenario);
        wait_for_event(&mut host, |host| host.settled());
        let observed = turn(&host, 2);
        assert_eq!(observed.snapshot.phase, Phase::Terminal);
        assert_eq!(observed.snapshot.stop_status, StopStatus::Stopped);
        assert!(!observed.fenced && !observed.acknowledged);
        assert!(observed.snapshot.vendor_session_id.is_none());
        if let Some(hint) = hint {
            assert!(text_seen(&host, 2, hint));
        }
        let (refusal, reason, message) = if hint.is_some() {
            (
                "workbench_client_not_signed_in",
                "sign_in",
                "Authentication required",
            )
        } else {
            (
                "workbench_acp_startup_unavailable",
                "agent_error",
                "The selected client closed before completing its startup handshake.",
            )
        };
        assert_eq!(observed.startup_refusal, Some(refusal));
        let read = observed.read(None).expect("startup refusal feedback");
        let failure = &read["turn"]["agent_failure"];
        assert_eq!(failure["code"], refusal);
        assert_eq!(failure["reason"], reason);
        assert_eq!(failure["message"], message);
        assert!(!read.to_string().contains("private-vendor-error-sentinel"));
    }
}

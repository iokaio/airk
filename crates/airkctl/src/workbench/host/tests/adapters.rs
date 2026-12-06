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
        acp::Client::Copilot => unreachable!(),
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
    for scenario in ["agy-approval", "agy-repeat"] {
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
    assert!(stopped.events.iter().any(
        |(_, event)| event["kind"] == "permission_resolved" && event["resolution"] == "expired"
    ));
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
        let refusal = if hint.is_some() {
            "workbench_client_not_signed_in"
        } else {
            "workbench_acp_startup_unavailable"
        };
        assert_eq!(observed.read(None), Err(refusal));
        assert!(!text_seen(&host, 2, "private-vendor-error-sentinel"));
    }
}

// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{cell::Cell, collections::BTreeSet};

fn identity(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

fn fixture_python() -> Option<PathBuf> {
    let executable = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join("python.exe"))
            .find(|candidate| candidate.is_file())
    });
    if executable.is_none() {
        eprintln!("skipped native Claude fixture: no absolute python.exe on PATH");
    }
    executable
}

fn prepare(root: &Path, python: &Path, scenario: &str) -> Prepared {
    let fake = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/dev/workbench-probes/fake_client.py")
        .canonicalize()
        .unwrap();
    let mut environment: BTreeMap<String, String> = std::env::vars()
        .filter(|(name, _)| matches!(name.to_ascii_uppercase().as_str(), "SYSTEMROOT" | "WINDIR"))
        .collect();
    environment.insert("TEMP".into(), root.display().to_string());
    environment.insert("TMP".into(), root.display().to_string());
    Prepared {
        launch: Launch {
            executable: python.to_path_buf(),
            cwd: root.canonicalize().unwrap(),
            environment,
            content: vec!["fixture prompt".into(), "fixture packet".into()],
            fixture_args: Some(vec![
                "-B".into(),
                fake.display().to_string(),
                "--claude-stream".into(),
                scenario.into(),
            ]),
        },
        packet_id: identity(90),
        packet_sha256: Sha256Digest::from_bytes([0xab; 32]),
        read_scope_id: Sha256Digest::from_bytes([0x51; 32]),
        adapter_version: "fixture".into(),
        destination: "local deterministic fixture".into(),
    }
}

fn request(host: &mut Host<'_>, id: u8, body: Value) -> Option<Value> {
    let wire = json!({"id":identity(id),"request":body});
    host.request(
        serde_json::from_str(&wire.to_string()).unwrap(),
        Instant::now(),
    )
}

fn hello(host: &mut Host<'_>, kind: &str) {
    assert_eq!(
        request(host, 8, json!({"hello":{"protocol":1,"owner_kind":kind}})).unwrap()["status"],
        "hello"
    );
}

fn start_body(click: u8) -> Value {
    json!({"send":{
        "conversation_id":identity(1),"click_id":identity(click),
        "packet":{"fixture_packet":"fixed"},"adapter_id":"claude","history":{"kind":"fresh"},
        "turn_kind":"work","edit_mode":"ask_before_editing","allow_subagents":false,
    }})
}

fn stop_body(click: u8) -> Value {
    json!({"stop":{"conversation_id":identity(1),"click_id":identity(click)}})
}

fn turn<'h>(host: &'h Host<'_>, click: u8) -> &'h Turn {
    &host.turns[&(identity(1), identity(click))]
}

fn wait_for_event(host: &mut Host<'_>, predicate: impl Fn(&Host<'_>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        host.tick(Instant::now());
        if predicate(host) {
            break;
        }
        assert!(Instant::now() < deadline, "fixture event did not complete");
        thread::yield_now();
    }
}

fn text_seen(host: &Host<'_>, click: u8, text: &str) -> bool {
    turn(host, click)
        .events
        .iter()
        .any(|(_, entry)| entry["kind"] == "output" && entry["text"] == text)
}

fn native_members(host: &Host<'_>, click: u8) -> BTreeSet<u32> {
    turn(host, click)
        .link
        .as_ref()
        .unwrap()
        .members()
        .into_iter()
        .collect()
}

#[test]
fn two_windows_stop_only_one_native_tree() {
    let Some(python) = fixture_python() else {
        return;
    };
    let temp_a = tempfile::tempdir().unwrap();
    let temp_b = tempfile::tempdir().unwrap();
    let fixture_a = |_: &SendTurn| Ok(prepare(temp_a.path(), &python, "children"));
    let fixture_b = |_: &SendTurn| Ok(prepare(temp_b.path(), &python, "hold"));
    let mut a = Host::new(OwnerKind::BrowserPage, &fixture_a).unwrap();
    let mut b = Host::new(OwnerKind::VscodePanel, &fixture_b).unwrap();
    hello(&mut a, "browser_page");
    hello(&mut b, "vscode_panel");
    assert_ne!(a.owner_id, b.owner_id);
    assert_eq!(
        request(&mut a, 9, start_body(2)).unwrap()["turn"]["phase"],
        "admitted"
    );
    assert_eq!(
        request(&mut b, 10, start_body(2)).unwrap()["turn"]["phase"],
        "admitted"
    );
    wait_for_event(&mut a, |a| text_seen(a, 2, "children ready"));
    wait_for_event(&mut b, |b| text_seen(b, 2, "streaming"));
    let members_a = native_members(&a, 2);
    let members_b = native_members(&b, 2);
    assert!(members_a.len() >= 3);
    assert!(!members_b.is_empty() && members_a.is_disjoint(&members_b));
    request(&mut a, 11, stop_body(2)).unwrap();
    wait_for_event(&mut a, |a| {
        turn(a, 2).snapshot.stop_status == StopStatus::Stopped
    });
    assert_eq!(native_members(&b, 2), members_b);
    assert!(turn(&b, 2).link.as_ref().unwrap().enqueue(
        json!({"type":"control_request","request":{"subtype":"fixture_next"}}),
        None,
    ));
    wait_for_event(&mut b, |b| text_seen(b, 2, "still streaming"));
    assert_eq!(turn(&b, 2).snapshot.phase, Phase::Streaming);
    request(&mut b, 12, stop_body(2)).unwrap();
    wait_for_event(&mut b, |h| h.settled());
}

#[test]
fn lost_acknowledgment_and_reader_reconnect_do_not_resend() {
    let Some(python) = fixture_python() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let admissions = Cell::new(0);
    let policy = |_: &SendTurn| {
        admissions.set(admissions.get() + 1);
        Ok(prepare(temp.path(), &python, "lost-ack"))
    };
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    let initial = request(&mut host, 9, start_body(2)).unwrap();
    assert_eq!(
        initial["turn"]["receipt"]["read_scope_id"],
        "5151515151515151515151515151515151515151515151515151515151515151"
    );
    let competing = request(&mut host, 10, start_body(3)).unwrap();
    assert_eq!(competing["code"], "workbench_active_turn_conflict");
    wait_for_event(&mut host, |h| h.settled());
    let read = request(
        &mut host,
        11,
        json!({"read":{
            "conversation_id":identity(1),"click_id":identity(2),
        }}),
    )
    .unwrap();
    assert_eq!(read["turn"]["phase"], "uncertain");
    assert_eq!(read["turn"]["uncertain_reason"], "vendor_ack_missing");
    assert_eq!(read["turn"]["receipt"], initial["turn"]["receipt"]);
    let duplicate = request(&mut host, 12, start_body(2)).unwrap();
    assert_eq!(duplicate["turn"], read["turn"]);
    assert_eq!(admissions.get(), 1);
    assert_eq!(host.turns.len(), 1);
}

#[test]
fn declined_permission_is_forwarded_once_and_stale_reply_is_refused() {
    let Some(python) = fixture_python() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, "approval"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    request(&mut host, 9, start_body(2)).unwrap();
    wait_for_event(&mut host, |h| {
        turn(h, 2).snapshot.phase == Phase::WaitingForApproval
    });
    let permission = turn(&host, 2).approval.as_ref().unwrap().id;
    let decision = json!({"decide_permission":{
        "conversation_id":identity(1),"click_id":identity(2),
        "permission_id":permission,"choice_id":"deny",
    }});
    assert!(request(&mut host, 11, decision.clone()).is_none());
    assert_eq!(turn(&host, 2).snapshot.phase, Phase::WaitingForApproval);
    assert_eq!(
        request(&mut host, 12, decision).unwrap()["code"],
        "workbench_permission_stale"
    );
    wait_for_event(&mut host, |h| {
        text_seen(h, 2, "denied")
            && turn(h, 2).snapshot.phase == Phase::Streaming
            && h.outcomes.iter().any(|outcome| {
                outcome["id"] == json!(identity(11))
                    && outcome["outcome"]["status"] == "permission_relayed"
            })
    });
    assert!(!temp.path().join("denied-canary.txt").exists());
    request(&mut host, 13, stop_body(2)).unwrap();
    wait_for_event(&mut host, |h| h.settled());
}

#[test]
fn interrupted_permission_relay_reports_unresolved_once() {
    let Some(python) = fixture_python() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, "approval"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    request(&mut host, 9, start_body(2)).unwrap();
    wait_for_event(&mut host, |h| {
        turn(h, 2).snapshot.phase == Phase::WaitingForApproval
    });
    let permission = turn(&host, 2).approval.as_ref().unwrap().id;
    assert!(
        request(
            &mut host,
            10,
            json!({"decide_permission":{
                "conversation_id":identity(1),"click_id":identity(2),
                "permission_id":permission,"choice_id":"deny",
            }})
        )
        .is_none()
    );
    assert_eq!(turn(&host, 2).snapshot.phase, Phase::WaitingForApproval);

    // Stop before the host consumes a writer acknowledgment.
    request(&mut host, 11, stop_body(2)).unwrap();
    wait_for_event(&mut host, |h| h.settled());
    let resolved: Vec<_> = turn(&host, 2)
        .events
        .iter()
        .filter(|(_, event)| event["kind"] == "permission_resolved")
        .map(|(_, event)| (event["permission_id"].clone(), event["resolution"].clone()))
        .collect();
    assert_eq!(resolved, [(json!(permission), json!("unresolved"))]);
    assert_eq!(
        host.outcomes,
        [reply(
            identity(10),
            refusal("workbench_permission_relay_unavailable")
        )]
    );
}

#[test]
fn unconfirmed_stop_keeps_capacity_until_the_native_job_drains() {
    let Some(python) = fixture_python() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, "children"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    request(&mut host, 9, start_body(2)).unwrap();
    wait_for_event(&mut host, |h| text_seen(h, 2, "children ready"));

    request(&mut host, 10, stop_body(2)).unwrap();
    let state = host.turns.get_mut(&(identity(1), identity(2))).unwrap();
    let deadline = state.drain_deadline.unwrap();
    state.poll_drain(deadline, |_| false);
    assert_eq!(state.snapshot.stop_status, StopStatus::StopUnconfirmed);
    assert!(native_members(&host, 2).len() >= 3);
    assert_eq!(
        request(&mut host, 11, start_body(3)).unwrap()["code"],
        "workbench_active_turn_conflict"
    );

    wait_for_event(&mut host, |h| h.settled());
    assert_eq!(turn(&host, 2).snapshot.stop_status, StopStatus::Stopped);
    assert_eq!(
        request(&mut host, 12, start_body(3)).unwrap()["turn"]["phase"],
        "admitted"
    );
    host.close(Instant::now(), false);
}

#[test]
fn initialization_refusal_or_wrong_mode_never_releases_prompt() {
    let Some(python) = fixture_python() else {
        return;
    };
    for scenario in ["init-error", "wrong-mode"] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, scenario));
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        request(&mut host, 9, start_body(2)).unwrap();
        wait_for_event(&mut host, |h| h.settled());
        let state = turn(&host, 2);
        assert!(!state.fenced, "{scenario} reached the send fence");
        assert!(matches!(
            state.snapshot.terminal_kind,
            Some(Terminal::Failed)
        ));
    }
}

#[test]
fn invalid_vendor_session_and_changed_permission_mode_lose_a_fenced_turn() {
    let Some(python) = fixture_python() else {
        return;
    };
    for scenario in ["invalid-session", "wrong-system-mode"] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, scenario));
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        request(&mut host, 9, start_body(2)).unwrap();
        wait_for_event(&mut host, |h| h.settled());
        let state = turn(&host, 2);
        assert!(state.fenced, "{scenario} never reached the send fence");
        assert_eq!(state.snapshot.phase, Phase::Uncertain);
        assert!(matches!(
            state.snapshot.uncertain_reason,
            Some(Uncertain::VendorAckMissing)
        ));
    }
}

#[test]
fn resumed_turn_requires_vendor_session_before_permission_or_result() {
    let Some(python) = fixture_python() else {
        return;
    };
    for scenario in [
        "unbound-permission",
        "unbound-resume",
        "mismatched-resume",
        "bound-resume",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, scenario));
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        let mut resumed = start_body(2);
        resumed["send"]["history"] =
            json!({"kind":"resume","vendor_session_id":"fake-claude-session"});
        request(&mut host, 9, resumed).unwrap();
        wait_for_event(&mut host, |h| h.settled());
        let state = turn(&host, 2);
        if scenario == "bound-resume" {
            assert!(matches!(
                state.snapshot.terminal_kind,
                Some(Terminal::Completed)
            ));
            assert_eq!(
                state.snapshot.vendor_session_id.as_deref(),
                Some("fake-claude-session")
            );
        } else {
            assert_eq!(state.snapshot.phase, Phase::Uncertain, "{scenario}");
            assert!(state.snapshot.vendor_session_id.is_none());
            assert!(
                state
                    .events
                    .iter()
                    .all(|(_, event)| event["kind"] != "permission_request")
            );
        }
    }
}

#[test]
fn phase_two_children_are_refused_before_packet_preparation() {
    let policy = |_: &SendTurn| panic!("unavailable children reached packet preparation");
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    let mut send = start_body(2);
    send["send"]["allow_subagents"] = json!(true);
    assert_eq!(
        request(&mut host, 9, send).unwrap(),
        refusal("workbench_subagents_off")
    );
    assert!(host.turns.is_empty());
}

#[test]
fn owner_loss_drains_active_descendants_and_closes_authority() {
    let Some(python) = fixture_python() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, "children"));
    let mut host = Host::new(OwnerKind::BrowserPage, &policy).unwrap();
    hello(&mut host, "browser_page");
    request(&mut host, 9, start_body(2)).unwrap();
    wait_for_event(&mut host, |h| text_seen(h, 2, "children ready"));
    assert!(native_members(&host, 2).len() >= 3);
    // The owning view disappears while the provider pipes remain open.
    host.close(Instant::now(), true);
    wait_for_event(&mut host, |h| h.settled());
    let turn = turn(&host, 2);
    assert_eq!(turn.snapshot.phase, Phase::Uncertain);
    assert_eq!(turn.snapshot.stop_status, StopStatus::Stopped);
    assert_eq!(
        request(&mut host, 10, start_body(3)).unwrap()["code"],
        "workbench_owner_closed"
    );
}

#[test]
fn owner_lease_does_not_bind_a_different_view_or_renew_after_expiry() {
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    let wrong = request(
        &mut host,
        3,
        json!({"hello":{"protocol":1,"owner_kind":"browser_page"}}),
    );
    assert_eq!(wrong.unwrap()["code"], "workbench_owner_unverified");
    hello(&mut host, "vscode_panel");
    let boundary = host.lease;
    host.tick(boundary);
    assert_eq!(
        request(&mut host, 4, json!({"renew_owner":{}})).unwrap()["code"],
        "workbench_owner_expired"
    );
}

#[test]
fn unverified_coordinator_refusal_uses_only_the_versioned_stdout_reply() {
    let mut stdout = Vec::new();
    let code = super::super::run(
        super::super::Command::Agent {
            action: super::super::AgentCommand::List,
        },
        &mut stdout,
    );
    assert_eq!(code, 1);
    let reply: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(reply["protocol"], 1);
    assert_eq!(
        reply["outcome"],
        refusal("workbench_child_authority_refused")
    );
    assert_eq!(stdout.last(), Some(&b'\n'));
}

#[test]
fn owner_close_before_start_never_releases_the_agent() {
    let Some(python) = fixture_python() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: &SendTurn| Ok(prepare(temp.path(), &python, "hold"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    request(&mut host, 9, start_body(2)).unwrap();
    assert_eq!(turn(&host, 2).snapshot.stop_status, StopStatus::NotStarted);
    host.close(Instant::now(), true);
    host.tick(Instant::now());
    let state = turn(&host, 2);
    assert!(!state.fenced);
    assert!(!state.active());
    assert_eq!(state.snapshot.stop_status, StopStatus::Stopped);
    assert!(matches!(
        state.snapshot.terminal_kind,
        Some(Terminal::Cancelled)
    ));
}

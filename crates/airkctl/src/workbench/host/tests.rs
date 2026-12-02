// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Sha256Digest,
    workbench_packet::{EvidenceDraft, EvidenceEdit, TurnDraft, TurnOutcome, freeze_turn},
};
use std::{
    cell::Cell,
    collections::BTreeSet,
    io::{BufRead, BufReader},
    process::{Command, Stdio},
};

const FIXTURE_ROLE: &str = "AIRK_TEST_WORKBENCH_FIXTURE";
const FIXTURE_TEST: &str = "workbench::host::tests::claude_fixture_subprocess";
const FIXTURE_ARGS: &[&str] = &["--ignored", "--exact", FIXTURE_TEST, "--nocapture"];

fn identity(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

const SCOPE_ID: Sha256Digest = Sha256Digest::from_bytes([0x51; 32]);
const FIXTURE_ROUTE: &str = "local deterministic fixture";

fn snapshot(
    prompt: &str,
    destination: &str,
) -> (SelectedScopeObservation, QualifiedOrigin, TurnRequest) {
    let vectors: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../airk-core/tests/fixtures/workbench_packet/cases-v1.json"
    )))
    .unwrap();
    let origin: QualifiedOrigin = serde_json::from_value(vectors["origin"].clone()).unwrap();
    let selection: SelectedScopeObservation = serde_json::from_value(json!({
        "project_ids":origin.project_ids,"index_ids":[origin.index_id],
        "selection":{"owner":"window","scope_identity":SCOPE_ID,"catalog_revision":1},
        "member_availability":"report","identity":Sha256Digest::from_bytes([0x37; 32]),
    }))
    .unwrap();
    let revision = identity(89);
    let draft = TurnDraft {
        revision,
        read_scope_id: selection.selection.scope_identity,
        destination: destination.into(),
        prompt: prompt.into(),
        history: Vec::new(),
        skill: None,
        context_enabled: true,
        attachment_budget_bytes: None,
        evidence: vec![EvidenceDraft {
            id: identity(88),
            origin: origin.clone(),
            lines: None,
            original_text: "fixture packet\r\nRésumé 🔎".into(),
            edit: EvidenceEdit::Original,
            removed: false,
            pinned: true,
        }],
    };
    let TurnOutcome::Ready { request, .. } = freeze_turn(&draft, revision, identity(90)).outcome
    else {
        panic!("1B fixture must freeze");
    };
    (selection, origin, *request)
}

fn prepare(root: &Path, scenario: &str) -> Prepared {
    let (current_scope, origin, confirmed) = snapshot("fixture prompt", FIXTURE_ROUTE);
    let conversation =
        ConversationScope::capture(current_scope.clone(), root.to_str().unwrap().to_owned())
            .unwrap();
    let mut environment: BTreeMap<String, String> = std::env::vars()
        .filter(|(name, _)| matches!(name.to_ascii_uppercase().as_str(), "SYSTEMROOT" | "WINDIR"))
        .collect();
    environment.insert("TEMP".into(), root.display().to_string());
    environment.insert("TMP".into(), root.display().to_string());
    environment.insert(FIXTURE_ROLE.into(), scenario.into());
    Prepared {
        launch: Launch {
            executable: std::env::current_exe().unwrap(),
            cwd: root.canonicalize().unwrap(),
            environment,
            content: Vec::new(),
            require_subscription: false,
            fixture_args: Some(FIXTURE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()),
            canary: None,
        },
        confirmed,
        conversation,
        current_scope,
        origins: vec![origin],
        adapter_version: "fixture".into(),
        destination: FIXTURE_ROUTE.into(),
    }
}

fn request(host: &mut Host<'_>, id: u8, body: Value) -> Option<Value> {
    request_at(host, id, body, Instant::now())
}

fn request_at(host: &mut Host<'_>, id: u8, body: Value, now: Instant) -> Option<Value> {
    let wire = json!({"id":identity(id),"request":body});
    host.request(serde_json::from_str(&wire.to_string()).unwrap(), now)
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
        "packet":snapshot("fixture prompt", FIXTURE_ROUTE).2,"adapter_id":"claude","history":{"kind":"fresh"},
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
    let temp_a = tempfile::tempdir().unwrap();
    let temp_b = tempfile::tempdir().unwrap();
    let fixture_a = |_: TurnKey| Ok(prepare(temp_a.path(), "children"));
    let fixture_b = |_: TurnKey| Ok(prepare(temp_b.path(), "hold"));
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
    let temp = tempfile::tempdir().unwrap();
    let admissions = Cell::new(0);
    let policy = |_: TurnKey| {
        admissions.set(admissions.get() + 1);
        Ok(prepare(temp.path(), "lost-ack"))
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
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(temp.path(), "approval"));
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
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(temp.path(), "approval"));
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
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(temp.path(), "children"));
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
    for scenario in ["init-error", "wrong-mode"] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Ok(prepare(temp.path(), scenario));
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
    for scenario in ["invalid-session", "wrong-system-mode"] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Ok(prepare(temp.path(), scenario));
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
    for scenario in [
        "unbound-permission",
        "unbound-resume",
        "mismatched-resume",
        "bound-resume",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Ok(prepare(temp.path(), scenario));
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
    let policy = |_: TurnKey| panic!("unavailable children reached packet preparation");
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
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(temp.path(), "children"));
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
fn renewing_owner_keeps_the_held_claim_deadline_and_closure_discards_claims() {
    use crate::contract::workbench_admission::native_claim_clock_ms;
    let vector: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i2/workbench_lifecycle/native-admission-claim.json"
    ))
    .unwrap();
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    hello(&mut host, "vscode_panel");
    let mut claim = vector["transfers"][0]["claim"].clone();
    claim["owner_generation"] = json!(host.owner_id);
    let hold = |claim| {
        json!({"workbench_admission_claim":{"transfer":{
            "claim":claim,"expires_at_ms":native_claim_clock_ms()+5_000,
        }}})
    };
    let now = Instant::now();
    let original_deadline = now + Duration::from_secs(2);
    host.lease = original_deadline;
    assert_eq!(
        request_at(&mut host, 9, hold(claim.clone()), now).unwrap()["status"],
        "workbench_admission_held"
    );
    assert_eq!(
        request_at(
            &mut host,
            10,
            json!({"renew_owner":{}}),
            now + Duration::from_secs(1),
        )
        .unwrap()["status"],
        "owner_renewed"
    );
    assert!(host.lease > original_deadline);
    let key = (
        serde_json::from_value(claim["conversation_id"].clone()).unwrap(),
        serde_json::from_value(claim["click_id"].clone()).unwrap(),
    );
    host.tick(original_deadline);
    assert!(!host.closed);
    assert!(host.claims.take(key, original_deadline).is_none());
    assert_eq!(
        request_at(&mut host, 11, hold(claim.clone()), original_deadline).unwrap()["code"],
        BINDING_MISMATCH
    );

    claim["claim_id"] = json!(identity(11));
    claim["click_id"] = json!(identity(12));
    assert_eq!(
        request_at(&mut host, 12, hold(claim), original_deadline).unwrap()["status"],
        "workbench_admission_held"
    );
    host.close(original_deadline, true);
    assert!(
        host.claims
            .take((key.0, identity(12)), original_deadline)
            .is_none()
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
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(temp.path(), "hold"));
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

#[test]
#[ignore = "launched as a native subprocess by the Workbench host tests"]
fn claude_fixture_subprocess() {
    let role = std::env::var(FIXTURE_ROLE).expect("fixture role");
    let mut output = std::io::stderr().lock();
    let mut input = std::io::stdin().lock();
    if role == "leaf" || role == "parent" {
        let _descendant = (role == "parent").then(|| start_fixture_descendant("leaf"));
        writeln!(output, "ready").unwrap();
        output.flush().unwrap();
        loop {
            std::thread::park();
        }
    }
    let mut send = |frame: Value| {
        writeln!(output, "{frame}").unwrap();
        output.flush().unwrap();
    };
    let init = fixture_frame(&mut input).unwrap();
    assert_eq!(init["request"]["subtype"], "initialize");
    send(json!({"type":"control_response","response":{
        "subtype": if role == "init-error" { "error" } else { "success" },
        "request_id":init["request_id"],"response":{
            "current_permission_mode":if role == "wrong-mode" { "acceptEdits" } else { "default" },
        },
    }}));
    let prompt = fixture_frame(&mut input);
    if role == "init-error" || role == "wrong-mode" {
        assert!(prompt.is_none(), "prompt sent without valid initialization");
        return;
    }
    let prompt = prompt.unwrap();
    assert_eq!(prompt["type"], "user");
    assert_eq!(prompt["message"]["content"][0]["text"], "fixture prompt");
    let attachment = prompt["message"]["content"][1]["text"].as_str().unwrap();
    assert_eq!(
        attachment.as_bytes(),
        snapshot("fixture prompt", FIXTURE_ROUTE)
            .2
            .attachment_bytes()
    );
    if role == "lost-ack" {
        return;
    }
    let session = "fake-claude-session";
    if matches!(
        role.as_str(),
        "invalid-session" | "unbound-resume" | "bound-resume" | "mismatched-resume"
    ) {
        let mut result = json!({"type":"result","is_error":false});
        match role.as_str() {
            "invalid-session" => result["session_id"] = json!(17),
            "bound-resume" => result["session_id"] = json!(session),
            "mismatched-resume" => result["session_id"] = json!("different-session"),
            _ => {}
        }
        send(result);
        return;
    }
    if role == "unbound-permission" {
        send(
            json!({"type":"control_request","request_id":"unbound-request",
                   "request":{"subtype":"can_use_tool","tool_name":"Write"}}),
        );
        let _ = fixture_frame(&mut input);
        return;
    }
    send(
        json!({"type":"system","subtype":"init","session_id":session,
            "permissionMode":if role == "wrong-system-mode" {"acceptEdits"} else {"default"},
        }),
    );
    send(json!({"type":"user","isReplay":true,"uuid":prompt["uuid"],"session_id":session}));
    let delta = |text| {
        json!({"type":"stream_event","session_id":session,"event":{
            "type":"content_block_delta","delta":{"type":"text_delta","text":text},
        }})
    };
    let _descendant = if role == "children" {
        let child = start_fixture_descendant("parent");
        send(delta("children ready"));
        Some(child)
    } else {
        send(delta("streaming"));
        None
    };
    if role == "approval" {
        send(
            json!({"type":"control_request","request_id":"fake-write","session_id":session,"request":{
                "subtype":"can_use_tool","tool_name":"Write","input":{
                    "file_path":std::env::current_dir().unwrap().join("denied-canary.txt"),"content":"probe",
                },
            }}),
        );
        let answer = fixture_frame(&mut input).unwrap();
        assert_eq!(answer["response"]["request_id"], "fake-write");
        assert_eq!(answer["response"]["response"]["behavior"], "deny");
        send(delta("denied"));
    }
    while let Some(message) = fixture_frame(&mut input) {
        assert_eq!(message["request"]["subtype"], "fixture_next");
        send(delta("still streaming"));
    }
}

#[test]
fn admission_rejects_bad_digest_scope_origin_route_and_replaced_preview() {
    let temp = tempfile::tempdir().unwrap();
    for scenario in [
        "digest",
        "scope",
        "stale scope",
        "origin",
        "route",
        "prompt",
    ] {
        let policy = |_: TurnKey| {
            let mut native = prepare(temp.path(), "hold");
            match scenario {
                "stale scope" => {
                    native.current_scope.selection.scope_identity =
                        Sha256Digest::from_bytes([0x72; 32])
                }
                "origin" => native.origins.clear(),
                "route" => native.destination = "another provider".into(),
                _ => {}
            }
            Ok(native)
        };
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        let mut send = start_body(2);
        let packet = &mut send["send"]["packet"];
        match scenario {
            "digest" => packet["packet_sha256"] = json!(Sha256Digest::from_bytes([0x73; 32])),
            "scope" => packet["read_scope_id"] = json!(Sha256Digest::from_bytes([0x74; 32])),
            "prompt" => packet["prompt"] = json!("changed prompt without a new attachment"),
            _ => {}
        }
        let code = if scenario == "route" {
            "workbench_route_unavailable"
        } else {
            "workbench_packet_binding_mismatch"
        };
        assert_eq!(
            request(&mut host, 9, send).unwrap(),
            refusal(code),
            "{scenario}"
        );
        assert!(host.turns.is_empty());
    }
}

#[test]
#[ignore = "one paid Claude Code canary, only with explicit operator-approved scratch root"]
fn paid_haiku_canary_through_framed_host() {
    use airk_ipc::frame::{read_frame, write_frame};

    let root = PathBuf::from(
        std::env::var_os("AIRK_WORKBENCH_CANARY_ROOT").expect("verified canary root"),
    );
    let root = root.canonicalize().unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../temp")
        .canonicalize()
        .unwrap();
    assert!(root.starts_with(&repo) && root != repo);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("one-attempt"))
        .expect("Canary root already used");
    let executable = PathBuf::from(std::env::var_os("APPDATA").unwrap())
        .join("npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe")
        .canonicalize()
        .unwrap();
    let mut environment: BTreeMap<String, String> = std::env::vars()
        .filter(|(key, _)| {
            matches!(
                key.to_ascii_uppercase().as_str(),
                "SYSTEMROOT"
                    | "WINDIR"
                    | "USERPROFILE"
                    | "APPDATA"
                    | "LOCALAPPDATA"
                    | "HOMEDRIVE"
                    | "HOMEPATH"
                    | "COMSPEC"
                    | "PATH"
            )
        })
        .collect();
    environment.insert("TEMP".into(), root.to_str().unwrap().into());
    environment.insert("TMP".into(), root.to_str().unwrap().into());
    // Git's environment expects ordinary drive syntax for this ceiling.
    environment.insert(
        "GIT_CEILING_DIRECTORIES".into(),
        root.parent()
            .unwrap()
            .to_str()
            .unwrap()
            .trim_start_matches(r"\\?\")
            .to_owned(),
    );
    environment.insert(
        "CLAUDE_CONFIG_DIR".into(),
        std::env::var("AIRK_WORKBENCH_CANARY_PROFILE").expect("verified Claude profile"),
    );
    let audit = claude::Canary::default();
    let route = "Claude Code first-party subscription";
    let (scope, origin, frozen) = snapshot("Reply exactly WB1C_BIND_OK. Use no tools.", route);
    let policy = |key: TurnKey| {
        if key != (identity(1), identity(2)) {
            return Err("workbench_packet_binding_mismatch");
        }
        Ok(Prepared {
            launch: Launch {
                executable: executable.clone(),
                cwd: root.clone(),
                environment: environment.clone(),
                content: Vec::new(),
                require_subscription: true,
                fixture_args: None,
                canary: Some(audit.clone()),
            },
            confirmed: frozen.clone(),
            conversation: ConversationScope::capture(scope.clone(), root.to_str().unwrap().into())
                .unwrap(),
            current_scope: scope.clone(),
            origins: vec![origin.clone()],
            adapter_version: "claude-stream/1".into(),
            destination: route.into(),
        })
    };

    thread::scope(|threads| {
        let (host_input, mut to_host) = std::io::pipe().unwrap();
        let (mut from_host, host_output) = std::io::pipe().unwrap();
        let serving = threads.spawn(|| {
            let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
            serve(host_input, host_output, &mut host, || true)
        });
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        threads.spawn(move || {
            while let Ok(Some(frame)) = read_frame::<_, Value>(&mut from_host) {
                if reply_tx.send(frame).is_err() {
                    break;
                }
            }
        });
        let mut exchange = |body: Value| {
            write_frame(&mut to_host, &json!({"id":identity(6),"request":body})).unwrap();
            reply_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("host reply")["outcome"]
                .clone()
        };
        assert_eq!(
            exchange(json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}))["status"],
            "hello"
        );
        let mut send = start_body(2);
        send["send"]["packet"] = json!(frozen);
        let admitted = exchange(send);
        assert_eq!(admitted["status"], "turn");
        let receipt = &admitted["turn"]["receipt"];
        assert_eq!(receipt["packet_sha256"], json!(frozen.packet_sha256()));
        assert_eq!(
            receipt["read_scope_id"],
            json!(scope.selection.scope_identity)
        );
        let deadline = Instant::now() + Duration::from_secs(70);
        let mut heartbeat = Instant::now() + Duration::from_secs(10);
        let read = json!({"read":{"conversation_id":identity(1),"click_id":identity(2)}});
        loop {
            if Instant::now() >= heartbeat {
                assert_eq!(
                    exchange(json!({"renew_owner":{}}))["status"],
                    "owner_renewed"
                );
                heartbeat = Instant::now() + Duration::from_secs(10);
            }
            let response = exchange(read.clone());
            let turn = &response["turn"];
            if turn["stop_status"] == "stopped" {
                // Usage projection is emitted after teardown even if the vendor declined.
                assert!(matches!(
                    turn["phase"].as_str(),
                    Some("terminal" | "uncertain")
                ));
                break;
            }
            assert!(Instant::now() < deadline, "canary did not settle");
        }
        assert_eq!(
            exchange(json!({"close_owner":{}}))["status"],
            "owner_closed"
        );
        drop(to_host);
        assert_eq!(serving.join().unwrap(), 0);
    });

    let observed = audit.lock().unwrap();
    println!(
        "{}",
        json!({
            "prompt_frames":observed.input.len(),
            "receipt_packet_sha256":frozen.packet_sha256(),
            "read_scope_id":frozen.read_scope_id(),
            "vendor":observed.result.as_ref().map(|value| json!({
                "total_cost_usd":value["total_cost_usd"], "usage":value["usage"],
                "modelUsage":value["modelUsage"],"is_error":value["is_error"],"num_turns":value["num_turns"],
            })),
        })
    );
    assert_eq!(observed.input.len(), 1);
    let frame: Value = serde_json::from_slice(&observed.input[0]).unwrap();
    let input = frame["message"]["content"].as_array().unwrap();
    assert_eq!(input.len(), 2);
    assert_eq!(input[0]["text"], frozen.prompt());
    let transmitted = input[1]["text"].as_str().unwrap().as_bytes();
    assert!(
        transmitted == frozen.attachment_bytes(),
        "transmitted attachment differs from the frozen preview"
    );
    let result = observed.result.as_ref().expect("vendor completion result");
    assert_eq!(result["is_error"], false);
    assert_eq!(result["num_turns"], 1);
    assert!(
        result["total_cost_usd"]
            .as_f64()
            .is_some_and(|usd| usd <= 0.50)
    );
    assert_eq!(
        result["result"].as_str().map(str::trim),
        Some("WB1C_BIND_OK")
    );
    println!(
        "frozen_attachment_bytes_equal=true bytes={}",
        transmitted.len()
    );
}

fn fixture_frame(input: &mut impl BufRead) -> Option<Value> {
    let mut line = String::new();
    (input.read_line(&mut line).unwrap() != 0).then(|| serde_json::from_str(&line).unwrap())
}

struct FixtureDescendant(std::process::Child);

impl Drop for FixtureDescendant {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_fixture_descendant(role: &str) -> FixtureDescendant {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(FIXTURE_ARGS)
        .env(FIXTURE_ROLE, role)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    BufReader::new(child.stderr.as_mut().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready.trim_end(), "ready");
    FixtureDescendant(child)
}

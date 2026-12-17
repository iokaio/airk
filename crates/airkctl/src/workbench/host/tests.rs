// SPDX-License-Identifier: Apache-2.0
use super::*;

mod adapters;
use airk_core::{
    identity::Sha256Digest,
    workbench_packet::{EvidenceDraft, EvidenceEdit, TurnDraft, TurnOutcome, freeze_turn},
};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

mod codex;
mod help_chat_route;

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
            origin: origin.clone().into(),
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
            require_account: false,
            acp: None,
            codex: false,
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

#[test]
fn vscode_feedback_form_is_native_and_blocks_secret_review_without_posting() {
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    hello(&mut host, "vscode_panel");
    let form = request(&mut host, 1, json!({"feedback_form":{}})).unwrap();
    assert_eq!(
        form["form"]["destination"],
        "github.com/iokaio/airk-feedback"
    );
    assert!(
        form["form"]["notice"]
            .as_str()
            .unwrap()
            .contains("publicly visible")
    );
    assert_eq!(form["form"]["kinds"].as_array().unwrap().len(), 3);

    let prepared = request(
        &mut host,
        2,
        json!({"feedback_prepare":{
            "kind":"bug",
            "title":"A visible title",
            "fields":[
                "-----BEGIN PRIVATE KEY-----", "Open Workbench and enter fictional data",
                "Expected result", "Actual result", "", "", ""
            ],
            "include_diagnostics":false
        }}),
    )
    .unwrap();
    assert_eq!(prepared["status"], "feedback_prepared");
    assert_eq!(
        prepared["review"]["redactions"][0]["field"],
        "Affected AIRK surface"
    );
    let review_id = prepared["review"]["review_id"].clone();
    let blocked = request(
        &mut host,
        3,
        json!({"feedback_submit":{"review_id":review_id,"duplicate_risk_digest":null}}),
    )
    .unwrap();
    assert_eq!(blocked["status"], "refused");
    assert_eq!(blocked["code"], "feedback_secrets_detected");
    let wrong = request(
        &mut host,
        4,
        json!({"feedback_submit":{"review_id":identity(99),"duplicate_risk_digest":null}}),
    )
    .unwrap();
    assert_eq!(wrong["status"], "refused");
    assert_eq!(wrong["code"], "feedback_review_stale");
}

#[test]
fn feedback_browser_owner_cannot_borrow_panel_authority() {
    let mut host = Host::new(OwnerKind::BrowserPage, &pending_packet_owner).unwrap();
    hello(&mut host, "browser_page");
    for body in [
        json!({"feedback_form":{}}),
        feedback_draft(),
        json!({"feedback_submit":{"review_id":identity(1),"duplicate_risk_digest":null}}),
        json!({"feedback_discard":{}}),
    ] {
        assert_eq!(
            request(&mut host, 1, body).unwrap()["code"],
            "feedback_owner_unverified"
        );
    }
}

fn feedback_draft() -> Value {
    json!({"feedback_prepare":{
        "kind":"feedback","title":"Public suggestion",
        "fields":["Workbench","Useful example","Café",""],
        "include_diagnostics":false
    }})
}

fn feedback_post(prepared: &Value, digest: Option<&str>) -> Value {
    json!({"feedback_submit":{
        "review_id":prepared["review"]["review_id"],"duplicate_risk_digest":digest
    }})
}

fn feedback_reply(host: &mut Host<'_>, id: u8, body: Value) -> Value {
    if let Some(refused) = request(host, id, body) {
        return refused;
    }
    wait_for_event(host, |host| host.feedback_delivery.is_none());
    let frame = host.outcomes.pop().unwrap();
    assert_eq!(frame["id"], json!(identity(id)));
    frame["outcome"].clone()
}

#[test]
fn feedback_confirmation_requires_the_warning_and_the_current_exact_review() {
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    hello(&mut host, "vscode_panel");
    host.feedback_submit = |review, digest| {
        let status = match digest {
            Some(digest) => {
                assert_eq!(digest, review.digest());
                "posted"
            }
            None => "feedback_duplicate_risk_unconfirmed",
        };
        crate::feedback::OwnerSubmission {
            status,
            message: status,
            issue_url: None,
        }
    };
    let first = request(&mut host, 1, feedback_draft()).unwrap();
    let digest = first["review"]["review_sha256"].as_str().unwrap();
    let guessed = feedback_post(&first, Some(digest));
    assert_eq!(
        request(&mut host, 2, guessed.clone()).unwrap()["code"],
        "feedback_review_stale"
    );
    assert_eq!(
        feedback_reply(&mut host, 3, feedback_post(&first, None))["code"],
        "feedback_duplicate_risk_unconfirmed"
    );
    assert_eq!(
        request(&mut host, 4, feedback_post(&first, Some(&"0".repeat(64)))).unwrap()["code"],
        "feedback_review_stale"
    );

    assert_eq!(
        request(&mut host, 5, json!({"feedback_discard":{}})).unwrap()["status"],
        "feedback_discarded"
    );
    let second = request(&mut host, 6, feedback_draft()).unwrap();
    assert_eq!(second["review"]["review_sha256"], digest);
    let approved = feedback_post(&second, Some(digest));
    for stale in [guessed, approved.clone()] {
        assert_eq!(
            request(&mut host, 7, stale).unwrap()["code"],
            "feedback_review_stale"
        );
    }
    assert_eq!(
        feedback_reply(&mut host, 8, feedback_post(&second, None))["code"],
        "feedback_duplicate_risk_unconfirmed"
    );
    let short_lease = Instant::now() + Duration::from_secs(2);
    host.lease = short_lease;
    assert_eq!(
        feedback_reply(&mut host, 9, approved.clone())["result"]["status"],
        "posted"
    );
    assert!(host.lease > short_lease);
    assert_eq!(
        request(&mut host, 10, approved).unwrap()["code"],
        "feedback_review_stale"
    );
}

const FEEDBACK_OWNER_FIXTURE: &str = "workbench::host::tests::feedback_custody_stdio_fixture";
const FEEDBACK_STOP_FIXTURE: &str = "workbench::host::tests::feedback_stop_stdio_fixture";

#[test]
#[ignore = "launched by the feedback custody process test"]
fn feedback_custody_stdio_fixture() {
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    host.feedback_submit = |review, digest| {
        crate::cli::feedback::tests::submit_owner_fixture(review, digest, Duration::from_secs(3))
    };
    assert_eq!(
        serve(std::io::stdin(), std::io::stderr(), &mut host, || true),
        0
    );
}

#[test]
#[ignore = "launched by the feedback Stop process test"]
fn feedback_stop_stdio_fixture() {
    let root = std::env::current_dir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(&root, "children"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    host.feedback_submit = |review, digest| {
        crate::cli::feedback::tests::submit_owner_fixture(review, digest, Duration::from_secs(35))
    };
    let bridge = std::env::var_os("AIRK_TEST_WORKBENCH_FEEDBACK_BRIDGE").is_some();
    let mut input = std::io::stdin();
    let mut output = std::io::stderr();
    if bridge {
        let hello: RequestFrame = airk_ipc::frame::read_frame(&mut input).unwrap().unwrap();
        let id = hello.id;
        let body = host.request(hello, Instant::now()).unwrap();
        assert_eq!(body["status"], "hello");
        airk_ipc::frame::write_frame(&mut output, &reply(id, body)).unwrap();
    } else {
        hello(&mut host, "vscode_panel");
    }
    assert_eq!(
        request(&mut host, 9, start_body(2)).unwrap()["status"],
        "turn"
    );
    wait_for_event(&mut host, |host| text_seen(host, 2, "children ready"));
    let members = native_members(&host, 2);
    if bridge {
        std::fs::write(
            root.join("members.json"),
            serde_json::to_vec(&members).unwrap(),
        )
        .unwrap();
    } else {
        airk_ipc::frame::write_frame(&mut output, &json!({"fixture_members":members})).unwrap();
    }
    assert_eq!(serve(input, output, &mut host, || true), 0);
}

pub(crate) fn feedback_bridge_fixture(
    fake: &crate::cli::feedback::tests::FakeGh,
) -> std::process::Child {
    let mut command = Command::new(std::env::current_exe().unwrap());
    fake.configure_owner_fixture(&mut command);
    command
        .args(["--ignored", "--exact", FEEDBACK_STOP_FIXTURE, "--nocapture"])
        .env("AIRK_TEST_WORKBENCH_FEEDBACK_BRIDGE", "1")
        .current_dir(fake.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

struct FeedbackOwnerFixture {
    process: FixtureDescendant,
    replies: mpsc::Receiver<Value>,
}

impl FeedbackOwnerFixture {
    fn launch(fake: &crate::cli::feedback::tests::FakeGh) -> Self {
        let mut owner = Self::spawn(fake, FEEDBACK_OWNER_FIXTURE);
        owner.send(
            1,
            json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}),
        );
        assert_eq!(owner.reply(1)["status"], "hello");
        owner
    }

    fn spawn(fake: &crate::cli::feedback::tests::FakeGh, fixture: &str) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        fake.configure_owner_fixture(&mut command);
        command.current_dir(fake.path());
        let mut process = FixtureDescendant(
            command
                .args(["--ignored", "--exact", fixture, "--nocapture"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let stderr = process.0.stderr.take().unwrap();
        let (send, replies) = mpsc::channel();
        thread::spawn(move || {
            let mut stream = BufReader::new(stderr);
            while let Ok(Some(frame)) = airk_ipc::frame::read_frame::<_, Value>(&mut stream) {
                if send.send(frame).is_err() {
                    break;
                }
            }
        });
        Self { process, replies }
    }

    fn send(&mut self, id: u8, body: Value) {
        airk_ipc::frame::write_frame(
            self.process.0.stdin.as_mut().unwrap(),
            &json!({"id":identity(id),"request":body}),
        )
        .unwrap();
    }

    fn reply(&self, id: u8) -> Value {
        self.reply_until(id, Instant::now() + Duration::from_secs(8))
    }

    fn reply_until(&self, id: u8, deadline: Instant) -> Value {
        let frame = self
            .replies
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        assert_eq!(frame["id"], json!(identity(id)));
        frame["outcome"].clone()
    }

    fn prepare(&mut self) -> Value {
        self.send(2, feedback_draft());
        let prepared = self.reply(2);
        assert_eq!(prepared["status"], "feedback_prepared");
        prepared
    }

    fn dispose(&mut self) {
        self.send(4, json!({"close_owner":{}}));
        drop(self.process.0.stdin.take());
    }
}

pub(crate) fn feedback_issue_pid(root: &Path) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = std::fs::read_to_string(root.join("issue.pid"))
            && let Ok(pid) = text.parse()
        {
            return pid;
        }
        assert!(
            Instant::now() < deadline,
            "fake gh did not receive the reviewed bytes"
        );
        thread::park_timeout(Duration::from_millis(10));
    }
}

#[test]
fn feedback_custody_survives_owner_reload_cli_and_close_during_delivery() {
    use crate::cli::feedback::tests::FakeGh;

    for mode in ["timeout", "close-then-post"] {
        let fake = FakeGh::new();
        std::fs::write(fake.path().join("behavior"), mode).unwrap();
        let mut owner = FeedbackOwnerFixture::launch(&fake);
        let prepared = owner.prepare();
        owner.send(3, feedback_post(&prepared, None));
        let issue = feedback_issue_pid(fake.path());
        let handles = [
            fixture_process_handle(owner.process.0.id()),
            fixture_process_handle(issue),
        ];
        owner.dispose();
        assert_eq!(owner.reply(4)["status"], "owner_closed");
        if mode == "close-then-post" {
            std::fs::write(fake.path().join("release-issue"), []).unwrap();
        }
        require_handles_signalled(&handles, 0);
        assert!(owner.process.0.wait().unwrap().success());
        let expected = if mode == "timeout" {
            "feedback_outcome_unknown"
        } else {
            "posted"
        };
        assert_eq!(owner.reply(3)["result"]["status"], expected);

        fake.assert_foreground_duplicate_refusal();
        // Model an extension reload or another window with a fresh process
        // and review ID using the same per-user fixture root.
        let mut replacement = FeedbackOwnerFixture::launch(&fake);
        let reopened = replacement.prepare();
        assert_ne!(
            prepared["review"]["review_id"],
            reopened["review"]["review_id"]
        );
        assert_eq!(
            prepared["review"]["review_sha256"],
            reopened["review"]["review_sha256"]
        );
        replacement.send(3, feedback_post(&reopened, None));
        assert_eq!(
            replacement.reply(3)["code"],
            "feedback_duplicate_risk_unconfirmed"
        );
        let events = std::fs::read_to_string(fake.path().join("events")).unwrap();
        assert_eq!(events.lines().collect::<Vec<_>>(), ["auth", "issue"]);

        std::fs::write(fake.path().join("behavior"), "posted").unwrap();
        let digest = reopened["review"]["review_sha256"].as_str().unwrap();
        let confirmed = feedback_post(&reopened, Some(digest));
        replacement.send(5, confirmed.clone());
        assert_eq!(replacement.reply(5)["result"]["status"], "posted");
        replacement.send(6, confirmed);
        assert_eq!(replacement.reply(6)["code"], "feedback_review_stale");
        let replacement_handle = fixture_process_handle(replacement.process.0.id());
        replacement.dispose();
        require_handles_signalled(&[replacement_handle], 1);
        assert!(replacement.process.0.wait().unwrap().success());
        let events = std::fs::read_to_string(fake.path().join("events")).unwrap();
        assert_eq!(
            events.lines().collect::<Vec<_>>(),
            ["auth", "issue", "auth", "issue"]
        );
    }
}

#[test]
fn workbench_host_open_hello_renew_and_tick_start_no_client_process() {
    let mut host = Host::new(OwnerKind::VscodePanel, &|_| panic!("unexpected launch")).unwrap();
    host.picker = || panic!("status would launch a client process");
    hello(&mut host, "vscode_panel");
    let now = Instant::now();
    host.tick(now);
    assert_eq!(
        request_at(&mut host, 9, json!({"renew_owner":{}}), now).unwrap()["status"],
        "owner_renewed"
    );
    host.tick(now + Duration::from_secs(1));
    assert!(host.turns.is_empty());
    host.picker = Vec::new;
    assert_eq!(
        request(&mut host, 10, json!({"capabilities":{}})).unwrap()["status"],
        "capabilities"
    );
}

#[test]
fn feedback_delivery_keeps_native_stop_and_job_drain_responsive() {
    use crate::cli::feedback::tests::FakeGh;
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};

    let fake = FakeGh::new();
    std::fs::write(fake.path().join("behavior"), "close-then-post").unwrap();
    let mut owner = FeedbackOwnerFixture::spawn(&fake, FEEDBACK_STOP_FIXTURE);
    let members = owner.replies.recv_timeout(Duration::from_secs(8)).unwrap();
    let handles =
        native_handles(serde_json::from_value(members["fixture_members"].clone()).unwrap());
    let prepared = owner.prepare();
    owner.send(3, feedback_post(&prepared, None));
    let issue = fixture_process_handle(feedback_issue_pid(fake.path()));
    owner.send(7, feedback_draft());
    assert_eq!(owner.reply(7)["code"], "feedback_submission_in_progress");

    // The fake gh cannot complete until this test releases it. Both the
    // Stop reply and the job drain must precede that release.
    let started = Instant::now();
    let deadline = started + DRAIN_LIMIT + TICK * 5;
    owner.send(5, stop_body(2));
    let stop = owner.reply_until(5, deadline);
    assert_eq!(stop["turn"]["terminal_kind"], "cancelled");
    assert_eq!(stop["turn"]["stop_status"], "stopping");
    require_handles_signalled_until(&handles, deadline, 0);
    loop {
        owner.send(
            6,
            json!({"read":{"conversation_id":identity(1),"click_id":identity(2),"cursor":null}}),
        );
        let snapshot = owner.reply_until(6, deadline);
        match snapshot["turn"]["stop_status"].as_str() {
            Some("stopped") => break,
            Some("stopping") => {}
            other => panic!("fixture Stop did not drain the turn: {other:?}"),
        }
    }
    // SAFETY: the wait-only handle names the witnessed fake gh process.
    assert_eq!(
        unsafe { WaitForSingleObject(issue.as_raw_handle(), 0) },
        WAIT_TIMEOUT
    );
    assert!(matches!(
        owner.replies.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    let stop_elapsed = started.elapsed();

    std::fs::write(fake.path().join("release-issue"), []).unwrap();
    let posted = owner.reply(3);
    assert_eq!(posted["result"]["status"], "posted");
    assert_eq!(
        posted["result"]["issue_url"],
        "https://github.com/iokaio/airk-feedback/issues/17"
    );
    assert_eq!(
        std::fs::read_to_string(fake.path().join("events")).unwrap(),
        "auth\nissue\n"
    );
    let owner_handle = fixture_process_handle(owner.process.0.id());
    owner.dispose();
    assert_eq!(owner.reply(4)["status"], "owner_closed");
    require_handles_signalled(&[owner_handle, issue], 1);
    assert!(owner.process.0.wait().unwrap().success());
    println!("stop_reply_and_tree_drain_ms={}", stop_elapsed.as_millis());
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

// Same owner requests as the three surface matrices. Only the launched protocol
// peer may edit the disposable file. An empty observed job proves settlement
// independently of the terminal event the UI renders.
const MATRIX_ANSWER: &str = "Use the settlement date documented in src/csv.rs:12.";
const MATRIX_PROGRESS: &str = "Checking the payout.";
const MATRIX_BEFORE: &str = "date = submitted\n";
const MATRIX_AFTER: &str = "date = settlement\n";

fn matrix_edit(allowed: bool) -> &'static str {
    let file = Path::new("src/csv.rs");
    assert_eq!(std::fs::read_to_string(file).unwrap(), MATRIX_BEFORE);
    if allowed {
        std::fs::write(file, MATRIX_AFTER).unwrap();
        "Changed src/csv.rs to use the settlement date."
    } else {
        "Edit refused. No files changed."
    }
}

#[test]
fn agent_matrix_native_outcomes() {
    for (kind, surface) in [
        (OwnerKind::BrowserPage, "browser_page"),
        (OwnerKind::VscodePanel, "vscode_panel"),
        (OwnerKind::TerminalConsole, "terminal_console"),
    ] {
        for agent in ["claude", "codex", "copilot"] {
            for action in ["answer", "allow", "deny", "stop"] {
                eprintln!("{surface} {agent} {action}");
                matrix_outcome(kind, surface, agent, action);
            }
        }
    }
}

#[test]
fn editor_owner_close_interrupts_every_agent_and_drains_its_job() {
    for agent in ["claude", "codex", "copilot"] {
        matrix_outcome(OwnerKind::VscodePanel, "vscode_panel", agent, "reload");
    }
}

fn matrix_outcome(kind: OwnerKind, surface: &str, agent: &str, action: &str) {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    let file = root.path().join("src/csv.rs");
    std::fs::write(&file, MATRIX_BEFORE).unwrap();
    // No edit stand-in knows the expected decision before it receives it.
    let role = match action {
        "answer" => "matrix-answer",
        "stop" | "reload" => "matrix-stop",
        _ => "matrix-edit",
    };
    let admission = |_: TurnKey| {
        if agent == "codex" {
            return Ok(codex::prepare_codex(root.path(), role));
        }
        let mut prepared = prepare(root.path(), role);
        prepared.adapter_version = if agent == "copilot" {
            prepared.launch.acp = Some(acp::Client::Copilot);
            prepared
                .launch
                .environment
                .insert(FIXTURE_ROLE.into(), format!("acp-{role}"));
            acp::ADAPTER_VERSION
        } else {
            claude::ADAPTER_VERSION
        }
        .into();
        Ok(prepared)
    };
    let mut host = Host::new(kind, &admission).unwrap();
    hello(&mut host, surface);
    let mut body = start_body(2);
    body["send"]["adapter_id"] = json!(agent);
    let sent = request(&mut host, 9, body).unwrap();
    assert_eq!(sent["turn"]["receipt"]["adapter_id"], agent, "{sent}");
    host.tick(Instant::now());
    let job = turn(&host, 2)
        .link
        .as_ref()
        .unwrap()
        .job_observer()
        .upgrade()
        .unwrap();
    assert!(!job.member_pids().unwrap().is_empty());
    let read = || json!({"read":{"conversation_id":identity(1),"click_id":identity(2)}});
    if action == "reload" {
        wait_for_event(&mut host, |h| text_seen(h, 2, MATRIX_PROGRESS));
        assert_eq!(
            request(&mut host, 10, json!({"close_owner":{}})).unwrap()["status"],
            "owner_closed"
        );
        wait_for_event(&mut host, |h| h.settled());
        assert!(job.member_pids().unwrap().is_empty(), "{agent}");
        assert_eq!(
            turn(&host, 2).drain_termination,
            Some(airk_core::agent_assist::receipt::Termination::Cancellation),
            "{agent}"
        );
        return;
    }
    let expected = match action {
        "answer" => MATRIX_ANSWER,
        "stop" => {
            wait_for_event(&mut host, |h| text_seen(h, 2, MATRIX_PROGRESS));
            assert_eq!(
                request(&mut host, 10, stop_body(2)).unwrap()["status"],
                "turn"
            );
            MATRIX_PROGRESS
        }
        _ => {
            wait_for_event(&mut host, |h| turn(h, 2).approval.is_some());
            let pending = request(&mut host, 10, read()).unwrap();
            let ask = pending["events"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["kind"] == "permission_request")
                .unwrap();
            let expected_review = if agent == "codex" {
                json!([{"label":"patch","text":"-submitted
+settlement"}])
            } else {
                json!([{"label":"before","text":"submitted"},{"label":"after","text":"settlement"}])
            };
            assert_eq!(ask["review"]["sections"], expected_review);
            assert_eq!(ask["review"]["shown_bytes"], ask["review"]["total_bytes"]);
            let (label, deny, allow) = match agent {
                "claude" => ("Edit", "Deny", "Allow once"),
                "codex" => ("Edit file", "Deny", "Allow once"),
                _ => (
                    "Edit settlement date",
                    "Reject this change",
                    "Approve this change",
                ),
            };
            assert_eq!(ask["action"], label);
            assert!(Path::new(ask["target_path"].as_str().unwrap()).ends_with("src/csv.rs"));
            assert_eq!(
                ask["options"],
                json!([
                    {"choice_id":"deny","label":deny}, {"choice_id":"allow","label":allow}
                ])
            );
            assert_eq!(std::fs::read_to_string(&file).unwrap(), MATRIX_BEFORE);
            let decision = json!({"decide_permission":{
                "conversation_id":identity(1),"click_id":identity(2),
                "permission_id":ask["permission_id"],"choice_id":action
            }});
            assert!(request(&mut host, 11, decision).is_none());
            if action == "allow" {
                "Changed src/csv.rs to use the settlement date."
            } else {
                "Edit refused. No files changed."
            }
        }
    };
    wait_for_event(&mut host, |h| h.settled());
    let result = request(&mut host, 12, read()).unwrap();
    assert_eq!(
        result["turn"]["terminal_kind"],
        if action == "stop" {
            "cancelled"
        } else {
            "completed"
        },
        "{result}"
    );
    assert_eq!(result["turn"]["stop_status"], "stopped");
    if action == "answer" {
        assert_eq!(
            turn(&host, 2).drain_termination,
            Some(airk_core::agent_assist::receipt::Termination::Exit { code: 0 }),
            "{agent} {surface}"
        );
    }
    let events = result["events"].as_array().unwrap();
    let output: Vec<_> = events
        .iter()
        .filter(|e| e["kind"] == "output")
        .map(|e| e["text"].as_str().unwrap())
        .collect();
    assert_eq!(output, [expected]);
    if role == "matrix-edit" {
        assert!(events.iter().any(|e| e["kind"] == "permission_resolved"
            && e["resolution"] == "answered"
            && e["choice_id"] == action));
    }
    assert!(job.member_pids().unwrap().is_empty());
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
        if action == "allow" {
            MATRIX_AFTER
        } else {
            MATRIX_BEFORE
        }
    );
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
    let admissions = AtomicUsize::new(0);
    let policy = |_: TurnKey| {
        admissions.fetch_add(1, Ordering::Relaxed);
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
    assert_eq!(admissions.load(Ordering::Relaxed), 1);
    assert_eq!(host.turns.len(), 1);
}

/// Review P1 for `7ba424022`: the Claude in-process turn server serves calls
/// only from the launched child's own stdio, after its init binds the vendor
/// session and reports the server connected. An earlier call returns no data
/// and never reaches the recording relay.
#[test]
fn claude_sdk_turn_server_serves_calls_only_after_the_bound_init() {
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(temp.path(), "sdk-evidence"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    request(&mut host, 9, start_body(2)).unwrap();
    let (relay, log) = recording::fixture_relay();
    host.turns
        .get_mut(&(identity(1), identity(2)))
        .unwrap()
        .evidence = Some(relay);
    wait_for_event(&mut host, |h| {
        text_seen(h, 2, "sdk read") && turn(h, 2).snapshot.phase == Phase::Terminal
    });
    let turn = turn(&host, 2);
    assert!(matches!(
        turn.snapshot.terminal_kind,
        Some(Terminal::Completed)
    ));
    assert_eq!(turn.startup_refusal, None);
    let seen = log.lock().unwrap().clone();
    assert!(
        matches!(
            seen.as_slice(),
            [(recording::FixtureKind::Call, false, Some(params))]
                if params.contains("\"pin\"")
        ),
        "{seen:?}"
    );
}

#[test]
fn claude_stop_after_prompt_fence_requires_the_matching_interrupt_reply() {
    for (role, terminal, reason) in [
        ("sdk-stop", Some("cancelled"), None),
        ("sdk-stop-refused", None, Some("vendor_ack_missing")),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Ok(prepare(temp.path(), role));
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        request(&mut host, 9, start_body(2)).unwrap();
        let (relay, log) = recording::fixture_relay();
        host.turns
            .get_mut(&(identity(1), identity(2)))
            .unwrap()
            .evidence = Some(relay);
        wait_for_event(&mut host, |h| turn(h, 2).evidence_verified);
        let state = turn(&host, 2);
        assert!(state.fenced);
        assert!(!state.acknowledged);
        assert_eq!(state.snapshot.phase, Phase::Admitted);

        let stopping = request(&mut host, 10, stop_body(2)).unwrap();
        assert_eq!(stopping["turn"]["phase"], "admitted");
        assert_eq!(stopping["turn"]["stop_status"], "stopping");
        wait_for_event(&mut host, |h| h.settled());
        let settled = turn(&host, 2).reply();
        assert_eq!(
            settled["turn"]["terminal_kind"].as_str(),
            terminal,
            "{role}"
        );
        assert_eq!(
            settled["turn"]["uncertain_reason"].as_str(),
            reason,
            "{role}"
        );
        assert_eq!(settled["turn"]["stop_status"], "stopped");
        assert!(log.lock().unwrap().is_empty());
    }
}

#[test]
fn claude_stop_keeps_the_first_terminal_outcome_in_either_frame_order() {
    use crate::workbench::native::ChildJob;
    use std::sync::Arc;

    let temp = tempfile::tempdir().unwrap();
    let now = Instant::now();
    for (result_first, expected) in [(true, "completed"), (false, "cancelled")] {
        let mut body = start_body(2);
        let input = serde_json::from_value(body["send"].take()).unwrap();
        let mut turn = Turn::admit(
            identity(1),
            input,
            prepare(temp.path(), "not-launched"),
            now,
        )
        .unwrap();
        turn.prepared = None;
        turn.fenced = true;
        turn.child_job = Some((
            Arc::new(ChildJob::unassigned().unwrap()),
            Arc::new(ChildJob::unassigned().unwrap()),
        ));
        turn.snapshot.stop_status = StopStatus::Stopping;
        turn.interrupt_deadline = Some(now + claude::INTERRUPT_LIMIT);
        let result = json!({"type":"result","is_error":false,"session_id":"fixture-session"});
        let interrupted = json!({"type":"control_response","response":{
            "subtype":"success","request_id":turn.claude_interrupt_id(),
        }});
        let frames = if result_first {
            [result, interrupted]
        } else {
            [interrupted, result]
        };

        let mut outcomes = Vec::new();
        for frame in frames {
            turn.vendor(frame, now, &mut outcomes);
            assert_eq!(turn.reply()["turn"]["terminal_kind"], expected);
        }
        assert!(turn.interrupt_deadline.is_none());
        assert!(turn.drain_deadline.is_some());
        assert_eq!(turn.snapshot.stop_status, StopStatus::Stopping);
        let read = turn.read(None).unwrap();
        let moot = read["events"].as_array().unwrap().iter().any(|event| {
            event["text"]
                == "Workbench kept Claude's result because it arrived before the interrupt reply.\n"
        });
        assert_eq!(moot, result_first);
    }
}

/// A Claude init that does not report the turn server connected refuses the
/// turn with the typed evidence reason, and no call reaches the relay.
#[test]
fn claude_init_without_the_turn_server_refuses_startup() {
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(temp.path(), "streaming"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    request(&mut host, 9, start_body(2)).unwrap();
    let (relay, log) = recording::fixture_relay();
    host.turns
        .get_mut(&(identity(1), identity(2)))
        .unwrap()
        .evidence = Some(relay);
    wait_for_event(&mut host, |h| turn(h, 2).snapshot.phase == Phase::Terminal);
    let turn = turn(&host, 2);
    assert_eq!(turn.startup_refusal, Some(evidence_mcp::UNAVAILABLE));
    assert!(matches!(
        turn.snapshot.terminal_kind,
        Some(Terminal::Refused)
    ));
    assert!(log.lock().unwrap().is_empty());
    wait_for_event(&mut host, |h| h.settled());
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
    let mut forged = decision.clone();
    forged["decide_permission"]["choice_id"] = json!("always_allow");
    assert_eq!(
        request(&mut host, 10, forged).unwrap()["code"],
        "workbench_permission_choice_refused"
    );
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
fn stopped_or_expired_permission_refuses_a_late_answer() {
    for expired in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let policy = |_: TurnKey| Ok(prepare(temp.path(), "approval"));
        let (kind, wire_kind) = if expired {
            (OwnerKind::VscodePanel, "vscode_panel")
        } else {
            (OwnerKind::BrowserPage, "browser_page")
        };
        let mut host = Host::new(kind, &policy).unwrap();
        hello(&mut host, wire_kind);
        request(&mut host, 9, start_body(2)).unwrap();
        wait_for_event(&mut host, |h| {
            turn(h, 2).snapshot.phase == Phase::WaitingForApproval
        });
        let permission = turn(&host, 2).approval.as_ref().unwrap().id;
        let decision = json!({"decide_permission":{
            "conversation_id":identity(1),"click_id":identity(2),
            "permission_id":permission,"choice_id":"deny",
        }});
        let refused = if expired {
            let boundary = host.lease;
            request_at(&mut host, 11, decision, boundary)
        } else {
            request(&mut host, 10, stop_body(2)).unwrap();
            request(&mut host, 11, decision)
        };
        assert_eq!(refused.unwrap()["code"], "workbench_permission_stale");
        assert!(turn(&host, 2).answer.is_none());
        assert!(turn(&host, 2).approval.is_none());
        wait_for_event(&mut host, |h| h.settled());
    }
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
    send["send"]["adapter_id"] = json!("copilot");
    send["send"]["allow_subagents"] = json!(true);
    assert_eq!(
        request(&mut host, 9, send).unwrap(),
        refusal("workbench_subagents_off")
    );
    assert!(host.turns.is_empty());
}

/// Approved 1.9 known issue: Claude safe mode drops the `airk-child` server,
/// so a Claude turn that asks for children is refused with its own reason,
/// before any packet preparation or launch, in every edit mode.
#[test]
fn claude_children_are_refused_with_a_typed_reason_before_launch() {
    let policy = |_: TurnKey| panic!("a refused Claude child turn reached packet preparation");
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    for (click, mode) in [
        (2, "full_access"),
        (3, "automatic"),
        (4, "ask_before_editing"),
    ] {
        let mut send = start_body(click);
        send["send"]["edit_mode"] = json!(mode);
        send["send"]["allow_subagents"] = json!(true);
        assert_eq!(
            request(&mut host, 9, send).unwrap(),
            refusal("workbench_claude_children_unavailable"),
            "{mode}"
        );
    }
    assert!(host.turns.is_empty());
    assert_eq!(
        crate::workbench::owner_refusal_message("workbench_claude_children_unavailable"),
        "Claude Code cannot start Workbench sub-agents in this release. Turn off Allow sub-agents, or use Copilot."
    );
    assert!(!acp::children_available("claude"));
    assert!(acp::children_available("copilot"));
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
    if role == "owner-loss-fixture" {
        owner_loss_fixture(&mut output);
        return;
    }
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
    if role.starts_with("help-chat") {
        help_chat_route::fixture(&role, &mut input, send);
        return;
    }
    if role == "acp-approval" || role.starts_with("acp-matrix-") {
        acp_fixture(&mut input, send, &role);
        return;
    }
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
    let attachment = if role == "role-review-child" {
        let blocks = prompt["message"]["content"].as_array().unwrap();
        let packet: Value =
            serde_json::from_str(blocks.last().unwrap()["text"].as_str().unwrap()).unwrap();
        assert_eq!(packet["schema"], "airk.workbench.attachment/1");
        let items = packet["items"].as_array().unwrap();
        let text = blocks[0]["text"].as_str().unwrap();
        if matches!(
            text,
            "Snapshot evidence fixture unchanged." | "Snapshot evidence fixture republished."
        ) {
            use sha2::{Digest, Sha256};
            let received = blocks.last().unwrap()["text"].as_str().unwrap();
            format!(
                "{text} Fixture received attachment SHA-256 {:x}",
                Sha256::digest(received.as_bytes())
            )
        } else {
            role_review_reply(text, items)
        }
    } else if role == "scope-owner-child" {
        assert_eq!(
            prompt["message"]["content"][0]["text"],
            "Check the isolated fixture."
        );
        assert_eq!(
            std::env::current_dir().unwrap().canonicalize().unwrap(),
            PathBuf::from(std::env::var_os("TMP").unwrap())
                .canonicalize()
                .unwrap()
        );
        String::new()
    } else {
        assert_eq!(prompt["message"]["content"][0]["text"], "fixture prompt");
        let attachment = prompt["message"]["content"][1]["text"].as_str().unwrap();
        assert_eq!(
            attachment.as_bytes(),
            snapshot("fixture prompt", FIXTURE_ROUTE)
                .2
                .attachment_bytes()
        );
        attachment.to_owned()
    };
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
    let sdk_call = |id: &str| {
        json!({"type":"control_request","request_id":id,"request":{"subtype":"mcp_message",
            "server_name":"airk-workbench","message":{"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"find_code","arguments":{"query":"pin"}}}}})
    };
    if role == "sdk-evidence" {
        // A call before the bound init must come back without data.
        send(sdk_call("early"));
        let reply = fixture_frame(&mut input).unwrap();
        assert_eq!(reply["response"]["request_id"], "early");
        let mcp = &reply["response"]["response"]["mcp_response"];
        assert_eq!(mcp["error"]["code"], -32000);
        assert!(mcp.get("result").is_none());
    }
    let mut init = json!({"type":"system","subtype":"init","session_id":session,
        "permissionMode":if role == "wrong-system-mode" {"acceptEdits"} else {"default"},
    });
    if role == "sdk-evidence" || role.starts_with("sdk-stop") {
        init["mcp_servers"] = json!([{"name":"airk-workbench","status":"connected"}]);
    }
    send(init);
    if role.starts_with("sdk-stop") {
        let interrupt = fixture_frame(&mut input).unwrap();
        assert_eq!(interrupt["type"], "control_request");
        assert_eq!(interrupt["request"]["subtype"], "interrupt");
        assert_eq!(
            interrupt["request_id"],
            format!("airk-interrupt-{}", prompt["uuid"].as_str().unwrap())
        );
        send(json!({"type":"control_response","response":{
            "subtype":"success","request_id":"foreign-interrupt",
        }}));
        send(json!({"type":"control_response","response":{
            "subtype":if role == "sdk-stop" { "success" } else { "error" },
            "request_id":interrupt["request_id"],
        }}));
        let _ = fixture_frame(&mut input);
        return;
    }
    send(json!({"type":"user","isReplay":true,"uuid":prompt["uuid"],"session_id":session}));
    if role == "sdk-evidence" {
        send(sdk_call("bound"));
        let reply = fixture_frame(&mut input).unwrap();
        assert_eq!(reply["response"]["request_id"], "bound");
        assert_eq!(
            reply["response"]["response"]["mcp_response"]["result"]["structuredContent"]["fixture"],
            "fixture read"
        );
        send(json!({"type":"stream_event","session_id":session,"event":{
            "type":"content_block_delta","delta":{"type":"text_delta","text":"sdk read"}}}));
        send(json!({"type":"result","session_id":session,"is_error":false}));
        return;
    }
    let delta = |text: &str| {
        json!({"type":"stream_event","session_id":session,"event":{
            "type":"content_block_delta","delta":{"type":"text_delta","text":text},
        }})
    };
    if role.starts_with("matrix-") {
        let text = match role.as_str() {
            "matrix-stop" => {
                send(delta(MATRIX_PROGRESS));
                let _ = fixture_frame(&mut input);
                return;
            }
            "matrix-answer" | "matrix-stubborn" => MATRIX_ANSWER,
            _ => {
                let edit = json!({"file_path":std::env::current_dir().unwrap().join("src/csv.rs"),
                    "old_string":"submitted","new_string":"settlement"});
                send(
                    json!({"type":"control_request","request_id":"edit","session_id":session,
                    "request":{"subtype":"can_use_tool","tool_name":"Edit","input":edit}}),
                );
                let reply = fixture_frame(&mut input).unwrap();
                assert_eq!(reply["response"]["request_id"], "edit");
                let decision = &reply["response"]["response"];
                match decision["behavior"].as_str().unwrap() {
                    "allow" => {
                        assert_eq!(decision["updatedInput"], edit);
                        matrix_edit(true)
                    }
                    "deny" => matrix_edit(false),
                    _ => panic!("unexpected Claude decision"),
                }
            }
        };
        send(delta(text));
        send(json!({"type":"result","session_id":session,"is_error":false}));
        if role == "matrix-stubborn" {
            loop {
                thread::park();
            }
        }
        return;
    }
    if role == "role-review-child" {
        send(delta(&attachment));
        send(json!({"type":"result","session_id":session,"is_error":false}));
        return;
    }
    let _descendant = if matches!(role.as_str(), "children" | "children-approval") {
        let child = start_fixture_descendant("parent");
        send(delta("children ready"));
        Some(child)
    } else {
        send(delta(if role == "preview-echo" {
            &attachment
        } else if role == "scope-owner-child" {
            "fixture cwd verified"
        } else {
            "streaming"
        }));
        None
    };
    if matches!(role.as_str(), "approval" | "children-approval") {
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
    let route = claude::NATIVE_DESTINATION;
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
                require_account: true,
                acp: None,
                codex: false,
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

fn copilot_startup_refusal_text(detail: Value, expected: &str) -> String {
    let temp = tempfile::tempdir().unwrap();
    let mut prepared = prepare(temp.path(), "not-launched");
    prepared.launch.acp = Some(acp::Client::Copilot);
    prepared.launch.require_account = true;
    let mut body = start_body(2);
    body["send"]["adapter_id"] = json!("copilot");
    let input = serde_json::from_value(body["send"].take()).unwrap();
    let now = Instant::now();
    let mut turn = Turn::admit(identity(1), input, prepared, now).unwrap();
    let response = json!({"jsonrpc":"2.0","id":1,"error":{
        "code":-32000,"message":"Authentication required","data":detail
    }});
    turn.vendor_acp(&response, now, &mut Vec::new());
    assert_eq!(turn.startup_refusal, Some(expected));
    assert!(matches!(
        turn.snapshot.terminal_kind,
        Some(Terminal::Refused)
    ));
    let text = turn
        .events
        .iter()
        .find_map(|(_, row)| row["text"].as_str())
        .unwrap();
    let failure = turn.snapshot.agent_failure.as_ref().unwrap();
    let command = failure.command.as_deref().unwrap();
    assert!(
        command.contains(&turn.cwd.display().to_string()),
        "{command}"
    );
    assert_eq!(text, failure.recovery_lines().join("\n") + "\n");
    assert!(text.contains(&format!("\n   {command}\n")), "{text}");
    assert!(
        text.contains("choose \"Yes, and remember this folder for future sessions\""),
        "{text}"
    );
    assert!(!turn.fenced);
    text.to_owned()
}

#[test]
fn copilot_startup_refusal_offers_both_checks_for_bare_authentication() {
    let text =
        copilot_startup_refusal_text(Value::Null, "workbench_copilot_startup_access_unverified");
    assert!(
        text.ends_with("4. If Copilot asks you to sign in, sign in, then retry.\n"),
        "{text}"
    );
}

#[test]
fn copilot_startup_refusal_gives_trust_only_for_explicit_folder_trust() {
    let text = copilot_startup_refusal_text(
        json!({"message":"Confirm folder trust"}),
        "workbench_copilot_folder_trust_required",
    );
    assert!(text.contains("3. Exit Copilot"), "{text}");
    assert!(!text.contains("sign in"), "{text}");
}

#[test]
fn acp_transfer_preserves_frozen_attachment_and_denies_only_on_human_answer() {
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| {
        let mut prepared = prepare(temp.path(), "acp-approval");
        prepared.launch.acp = Some(acp::Client::Copilot);
        Ok(prepared)
    };
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    let mut body = start_body(2);
    body["send"]["adapter_id"] = json!("copilot");
    assert_eq!(
        request(&mut host, 9, body).unwrap()["turn"]["phase"],
        "admitted"
    );
    wait_for_event(&mut host, |host| turn(host, 2).approval.is_some());
    let permission = turn(&host, 2).approval.as_ref().unwrap().id;
    assert_ne!(turn(&host, 2).snapshot.vendor_session_id.as_deref(), None);
    assert_eq!(turn(&host, 2).snapshot.phase, Phase::WaitingForApproval);
    assert!(!text_seen(&host, 2, "denial observed"));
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
    wait_for_event(&mut host, |host| {
        host.settled() && text_seen(host, 2, "denial observed")
    });
    assert_eq!(turn(&host, 2).snapshot.stop_status, StopStatus::Stopped);
    assert_eq!(
        host.outcomes.last().unwrap()["outcome"]["status"],
        "permission_relayed"
    );
}

#[test]
fn copilot_tool_activity_acknowledges_without_completing_the_prompt() {
    let admitted = Instant::now();
    let (_root, mut turn) = copilot_lifecycle_fixture("acp-matrix-tool-only", admitted);
    let mut outcomes = Vec::new();
    // Drive the same host input dispatch with an injected clock and queued ACP frames.
    advance_copilot_fixture(&mut turn, admitted, &mut outcomes, |frame| {
        frame["params"]["update"]["sessionUpdate"] == "tool_call"
    });
    assert!(
        turn.acknowledged,
        "same-session tool work acknowledges the prompt"
    );
    turn.tick(admitted + ACK_LIMIT, &mut outcomes);
    assert_eq!(turn.snapshot.phase, Phase::Acknowledged);
    assert!(turn.snapshot.terminal_kind.is_none());
    turn.stop(admitted + ACK_LIMIT, false, &mut outcomes);
    assert!(matches!(
        turn.snapshot.terminal_kind,
        Some(Terminal::Cancelled)
    ));
}

#[test]
fn claude_completed_turn_has_time_to_exit_before_forced_windows_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let admission = |_: TurnKey| Ok(prepare(root.path(), "matrix-stubborn"));
    let mut host = Host::new(OwnerKind::BrowserPage, &admission).unwrap();
    hello(&mut host, "browser_page");
    let now = Instant::now();
    assert_eq!(
        request_at(&mut host, 9, start_body(2), now).unwrap()["status"],
        "turn"
    );
    let until = Instant::now() + Duration::from_secs(5);
    while !matches!(
        turn(&host, 2).snapshot.terminal_kind,
        Some(Terminal::Completed)
    ) {
        host.tick(now);
        assert!(Instant::now() < until, "stand-in did not complete");
        thread::yield_now();
    }
    let turn = host.turns.get_mut(&(identity(1), identity(2))).unwrap();
    turn.poll_drain(now + Duration::from_millis(250), |_| {
        panic!(
            "the protocol succeeded, but the Windows job was forced to exit before its EOF grace"
        );
    });
    let deadline = turn.drain_deadline.unwrap();
    finish_fixture_drain(turn, deadline);
    assert_eq!(
        turn.drain_termination,
        Some(airk_core::agent_assist::receipt::Termination::Unknown)
    );
}

#[test]
fn copilot_completed_turn_closes_input_before_terminating_job() {
    let admitted = Instant::now();
    let (_root, mut turn) = copilot_lifecycle_fixture("acp-matrix-eof", admitted);
    let mut outcomes = Vec::new();
    advance_copilot_fixture(&mut turn, admitted, &mut outcomes, |frame| {
        frame["result"]["stopReason"] == "end_turn"
    });
    assert!(matches!(
        turn.snapshot.terminal_kind,
        Some(Terminal::Completed)
    ));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut exit = None;
    while turn.drain_deadline.is_some() {
        turn.poll_drain(admitted, |link| {
            let drained = link.drain();
            exit = link.observed_exit().or(exit);
            drained
        });
        assert!(
            Instant::now() < deadline,
            "fixture did not exit on stdin EOF"
        );
        thread::yield_now();
    }
    assert!(
        matches!(
            exit,
            Some(airk_core::agent_assist::receipt::Termination::Exit { code: 0 })
        ),
        "expected the stand-in's natural exit status, got {exit:?}"
    );
    assert_eq!(turn.snapshot.stop_status, StopStatus::Stopped);
}

#[test]
fn copilot_silent_prompt_accepts_a_late_first_answer() {
    let admitted = Instant::now();
    let (_root, mut turn) = copilot_lifecycle_fixture("acp-matrix-silent", admitted);
    let mut outcomes = Vec::new();
    wait_for_fixture_prompt(&mut turn, admitted, &mut outcomes);
    let late = admitted + Duration::from_secs(60);
    turn.tick(late, &mut outcomes);
    assert_eq!(turn.snapshot.phase, Phase::Admitted);
    assert!(!turn.acknowledged);
    assert!(turn.snapshot.agent_failure.is_none());

    turn.vendor_acp(
        &copilot_update(json!({"sessionUpdate":"agent_message_chunk",
            "content":{"type":"text","text":"late fixture answer"}})),
        late,
        &mut outcomes,
    );
    assert!(turn.acknowledged);
    assert_eq!(turn.snapshot.phase, Phase::Streaming);
    turn.vendor_acp(
        &json!({"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}),
        late,
        &mut outcomes,
    );
    assert!(matches!(
        turn.snapshot.terminal_kind,
        Some(Terminal::Completed)
    ));
    assert!(
        turn.events
            .iter()
            .any(|(_, event)| event["text"] == "late fixture answer")
    );
}

#[test]
fn copilot_thought_acknowledges_without_exposing_thought_text() {
    let admitted = Instant::now();
    let (_root, mut turn) = copilot_lifecycle_fixture("acp-matrix-silent", admitted);
    let mut outcomes = Vec::new();
    wait_for_fixture_prompt(&mut turn, admitted, &mut outcomes);
    for update in [
        json!({"sessionUpdate":"usage_update"}),
        json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":""}}),
    ] {
        turn.vendor_acp(&copilot_update(update), admitted, &mut outcomes);
        assert!(!turn.acknowledged);
    }
    let thought = json!({"sessionUpdate":"agent_thought_chunk",
        "content":{"type":"text","text":"private fixture thought"}});
    let mut foreign = copilot_update(thought.clone());
    foreign["params"]["sessionId"] = json!("foreign-session");
    turn.vendor_acp(&foreign, admitted, &mut outcomes);
    assert!(!turn.acknowledged);
    turn.vendor_acp(&copilot_update(thought), admitted, &mut outcomes);
    assert!(turn.acknowledged);
    assert_eq!(turn.snapshot.phase, Phase::Acknowledged);
    assert!(
        !turn
            .events
            .iter()
            .any(|(_, event)| event["kind"] == "output")
    );
}

#[test]
fn copilot_silent_prompt_can_be_stopped_or_lose_its_owner() {
    for owner_lost in [false, true] {
        let admitted = Instant::now();
        let (_root, mut turn) = copilot_lifecycle_fixture("acp-matrix-silent", admitted);
        let mut outcomes = Vec::new();
        wait_for_fixture_prompt(&mut turn, admitted, &mut outcomes);
        let late = admitted + Duration::from_secs(60);
        turn.tick(late, &mut outcomes);
        turn.stop(late, owner_lost, &mut outcomes);
        assert_eq!(turn.snapshot.phase, Phase::Uncertain);
        assert!(match turn.snapshot.uncertain_reason {
            Some(Uncertain::OwnerLostAfterFence) => owner_lost,
            Some(Uncertain::VendorAckMissing) => !owner_lost,
            _ => false,
        });
        assert_eq!(turn.snapshot.stop_status, StopStatus::Stopping);
        finish_fixture_drain(&mut turn, late);
    }
}

#[test]
fn copilot_silent_prompt_ends_when_the_process_exits() {
    let admitted = Instant::now();
    let (_root, mut turn) = copilot_lifecycle_fixture("acp-matrix-exit-silent", admitted);
    let mut outcomes = Vec::new();
    wait_for_fixture_prompt(&mut turn, admitted, &mut outcomes);
    let limit = Instant::now() + Duration::from_secs(3);
    let late = admitted + Duration::from_secs(60);
    while turn.link.is_some() {
        turn.tick(late, &mut outcomes);
        assert!(Instant::now() < limit, "exited fixture was not drained");
        thread::yield_now();
    }
    assert_eq!(turn.snapshot.phase, Phase::Uncertain);
    assert!(matches!(
        turn.snapshot.uncertain_reason,
        Some(Uncertain::VendorAckMissing)
    ));
    assert!(!turn.acknowledged);
    assert!(turn.snapshot.agent_failure.is_some());
}

fn wait_for_fixture_prompt(turn: &mut Turn, admitted: Instant, outcomes: &mut Vec<Value>) {
    advance_copilot_fixture(turn, admitted, outcomes, |frame| {
        frame["result"]["sessionId"].is_string()
    });
    assert!(turn.fenced && !turn.acknowledged);
}

fn copilot_update(update: Value) -> Value {
    json!({"jsonrpc":"2.0","method":"session/update","params":{
        "sessionId":"fixture-copilot-session","update":update
    }})
}

fn finish_fixture_drain(turn: &mut Turn, now: Instant) {
    let wait = Instant::now() + Duration::from_secs(3);
    while turn.drain_deadline.is_some() {
        turn.poll_drain(now, Link::drain);
        assert!(Instant::now() < wait, "fixture job did not drain");
        thread::yield_now();
    }
    assert_eq!(turn.snapshot.stop_status, StopStatus::Stopped);
}

#[test]
fn copilot_completed_turn_still_terminates_job_at_deadline_or_stop() {
    for stop in [false, true] {
        let admitted = Instant::now();
        let (_root, mut turn) = copilot_lifecycle_fixture("acp-matrix-stubborn", admitted);
        let mut outcomes = Vec::new();
        advance_copilot_fixture(&mut turn, admitted, &mut outcomes, |frame| {
            frame["result"]["stopReason"] == "end_turn"
        });
        let deadline = turn.drain_deadline.unwrap();
        turn.poll_drain(admitted, |_| {
            panic!("host terminated before the drain deadline")
        });
        assert_eq!(turn.snapshot.stop_status, StopStatus::Stopping);
        let now = if stop {
            turn.stop(admitted, false, &mut outcomes);
            admitted
        } else {
            deadline
        };
        let wait = Instant::now() + Duration::from_secs(3);
        while turn.drain_deadline.is_some() {
            turn.poll_drain(now, Link::drain);
            assert!(Instant::now() < wait, "fixture job did not drain");
            thread::yield_now();
        }
        assert_eq!(turn.snapshot.stop_status, StopStatus::Stopped);
        assert!(matches!(
            turn.snapshot.terminal_kind,
            Some(Terminal::Completed)
        ));
    }
}

#[test]
fn copilot_read_only_eof_grace_allows_one_next_turn() {
    let admitted = Instant::now();
    let (root, mut prior) = copilot_lifecycle_fixture("acp-matrix-stubborn", admitted);
    let mut outcomes = Vec::new();
    advance_copilot_fixture(&mut prior, admitted, &mut outcomes, |frame| {
        frame["result"]["stopReason"] == "end_turn"
    });
    assert_eq!(
        prior.drain_deadline,
        Some(admitted + Duration::from_secs(1))
    );
    let after_old_limit = admitted + Duration::from_millis(250);
    prior.poll_drain(after_old_limit, |_| {
        panic!("Copilot still has time to exit")
    });
    let policy = |_: TurnKey| Ok(prepare(root.path(), "answer"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    host.turns.insert((identity(1), identity(2)), prior);
    assert!(request_at(&mut host, 20, start_body(3), after_old_limit).is_none());
    assert!(request_at(&mut host, 22, start_body(3), after_old_limit).is_none());
    assert!(!host.turns.contains_key(&(identity(1), identity(3))));
    let third = request_at(&mut host, 21, start_body(4), after_old_limit).unwrap();
    assert_eq!(third["code"], "workbench_active_turn_conflict");
    let first = host.turns.get_mut(&(identity(1), identity(2))).unwrap();
    first.stop(after_old_limit, false, &mut Vec::new());
    finish_fixture_drain(first, after_old_limit);
    host.poll_pending_sends(after_old_limit);
    assert_eq!(turn(&host, 3).snapshot.phase, Phase::Admitted);
    for (outcome, request) in host.outcomes.iter().zip([20, 22]) {
        assert_eq!(outcome["id"], json!(identity(request)));
        assert_eq!(
            outcome["outcome"]["turn"]["receipt"]["click_id"],
            json!(identity(3))
        );
    }
    assert_eq!(host.outcomes.len(), 2);
    assert!(host.pending_sends.is_empty());
}

#[test]
fn copilot_queued_send_is_refused_on_stop_or_owner_loss() {
    for owner_lost in [false, true] {
        let admitted = Instant::now();
        let (root, mut prior) = copilot_lifecycle_fixture("acp-matrix-stubborn", admitted);
        advance_copilot_fixture(&mut prior, admitted, &mut Vec::new(), |frame| {
            frame["result"]["stopReason"] == "end_turn"
        });
        let policy = |_: TurnKey| Ok(prepare(root.path(), "answer"));
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        host.turns.insert((identity(1), identity(2)), prior);
        assert!(request_at(&mut host, 20, start_body(3), admitted).is_none());
        let expected = if owner_lost {
            host.close(admitted, true);
            "workbench_owner_closed"
        } else {
            let stopped = request_at(&mut host, 21, stop_body(3), admitted).unwrap();
            assert_eq!(stopped["code"], "workbench_send_stopped");
            "workbench_send_stopped"
        };
        let first = host.turns.get_mut(&(identity(1), identity(2))).unwrap();
        first.stop(admitted, false, &mut Vec::new());
        finish_fixture_drain(first, admitted);
        host.poll_pending_sends(admitted);
        assert!(!host.turns.contains_key(&(identity(1), identity(3))));
        assert_eq!(host.outcomes[0]["id"], json!(identity(20)));
        assert_eq!(host.outcomes[0]["outcome"]["code"], expected);
    }
}

fn copilot_lifecycle_fixture(role: &str, admitted: Instant) -> (tempfile::TempDir, Turn) {
    let root = tempfile::tempdir().unwrap();
    let mut prepared = prepare(root.path(), role);
    prepared.launch.acp = Some(acp::Client::Copilot);

    prepared.launch.content = claude::turn_content(&prepared.confirmed);
    let mut body = start_body(2);
    body["send"]["adapter_id"] = json!("copilot");
    body["send"]["edit_mode"] = json!("read_only");
    body["send"]["turn_kind"] = json!("read_only");
    let input = serde_json::from_value(body["send"].take()).unwrap();
    let mut turn = Turn::admit(identity(1), input, prepared, admitted).unwrap();
    turn.tick(admitted, &mut Vec::new());
    (root, turn)
}

fn advance_copilot_fixture(
    turn: &mut Turn,
    now: Instant,
    outcomes: &mut Vec<Value>,
    until: impl Fn(&Value) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        for event in turn.link.as_ref().unwrap().take_events() {
            if let Event::Frame(frame) = event {
                turn.vendor_acp(&frame, now, outcomes);
                if until(&frame) {
                    return;
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "fixture ACP frame missing in {:?} (last diagnostic: {:?})",
            turn.snapshot.phase,
            turn.link
                .as_ref()
                .and_then(Link::take_diagnostic)
                .map(|diagnostic| {
                    diagnostic
                        .feedback(&turn.input.adapter_id, &turn.cwd)
                        .message
                })
        );
        thread::yield_now();
    }
}

fn acp_fixture(input: &mut impl BufRead, mut send: impl FnMut(Value), role: &str) {
    let init = fixture_frame(input).unwrap();
    assert_eq!(init["method"], "initialize");
    assert_eq!(init["params"]["clientCapabilities"], json!({}));
    let reply = |id: &Value, result: Value| json!({"jsonrpc":"2.0","id":id,"result":result});
    send(reply(&init["id"], json!({"protocolVersion":1})));
    let new = fixture_frame(input).unwrap();
    assert_eq!(new["method"], "session/new");
    assert_eq!(new["params"]["mcpServers"], json!([]));
    let root = PathBuf::from(new["params"]["cwd"].as_str().unwrap());
    let session = "fixture-copilot-session";
    send(reply(
        &new["id"],
        json!({
            "sessionId":session,
            "modes":{"currentModeId":"https://agentclientprotocol.com/protocol/session-modes#agent"},
            "models":{"currentModelId":"mai-code-2"},
            "configOptions":[{"id":"allow_all","currentValue":"off"}]
        }),
    ));
    let prompt = fixture_frame(input).unwrap();
    assert_eq!(prompt["method"], "session/prompt");
    assert_eq!(prompt["params"]["sessionId"], session);
    assert_eq!(prompt["params"]["prompt"][0]["text"], "fixture prompt");
    assert_eq!(
        prompt["params"]["prompt"][1]["text"]
            .as_str()
            .unwrap()
            .as_bytes(),
        snapshot("fixture prompt", FIXTURE_ROUTE)
            .2
            .attachment_bytes()
    );
    if role == "acp-matrix-exit-silent" {
        std::process::exit(7);
    }
    if role == "acp-matrix-silent" {
        let _ = fixture_frame(input);
        return;
    }
    if role == "acp-matrix-tool-only" {
        send(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,
                "update":{"sessionUpdate":"tool_call","toolCallId":"read-1","status":"in_progress"},
            }}),
        );
        let _ = fixture_frame(input);
        return;
    }
    if role.starts_with("acp-matrix-") {
        let text = match role {
            "acp-matrix-answer" | "acp-matrix-eof" | "acp-matrix-stubborn" => MATRIX_ANSWER,
            "acp-matrix-stop" => MATRIX_PROGRESS,
            _ => {
                send(copilot_update(json!({
                    "sessionUpdate":"tool_call_update",
                    "toolCallId":"settlement-edit",
                    "content":[{"type":"diff","path":root.join("src/csv.rs"),
                        "oldText":"submitted","newText":"settlement"}],
                })));
                send(
                    json!({"jsonrpc":"2.0","id":37,"method":"session/request_permission","params":{
                        "sessionId":session,
                        "toolCall":{"toolCallId":"settlement-edit","kind":"edit","title":"Edit settlement date",
                            "locations":[{"path":root.join("src/csv.rs")}]},
                        "options":[{"kind":"allow_once","optionId":"fixtureAllow","name":"Approve this change"},
                            {"kind":"reject_once","optionId":"fixtureDeny","name":"Reject this change"}],
                    }}),
                );
                let answer = fixture_frame(input).unwrap();
                assert_eq!(answer["id"], 37);
                let outcome = &answer["result"]["outcome"];
                assert_eq!(outcome["outcome"], "selected");
                match outcome["optionId"].as_str().unwrap() {
                    "fixtureAllow" => matrix_edit(true),
                    "fixtureDeny" => matrix_edit(false),
                    _ => panic!("unexpected ACP decision"),
                }
            }
        };
        send(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,
                "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}},
            }}),
        );
        if role == "acp-matrix-stop" {
            let _ = fixture_frame(input);
        } else {
            send(reply(&prompt["id"], json!({"stopReason":"end_turn"})));
            if role == "acp-matrix-eof" {
                assert!(fixture_frame(input).is_none());
            }
            if role == "acp-matrix-stubborn" {
                loop {
                    thread::park();
                }
            }
        }
        return;
    }
    send(
        json!({"jsonrpc":"2.0","id":37,"method":"session/request_permission","params":{
            "sessionId":session,
            "toolCall":{"kind":"edit","locations":[{"path":root.join("fixture.txt")}]},
            "options":[{"kind":"allow_once","optionId":"fixtureAllow"},{"kind":"reject_once","optionId":"fixtureDeny"}],
        }}),
    );
    let answer = fixture_frame(input).unwrap();
    assert_eq!(
        answer,
        reply(
            &json!(37),
            json!({"outcome":{"outcome":"selected","optionId":"fixtureDeny"}})
        )
    );
    send(
        json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"denial observed"}},
        }}),
    );
    send(reply(&prompt["id"], json!({"stopReason":"end_turn"})));
}

#[test]
fn twenty_windows_native_process_tree_cleanup_trials() {
    // Take process handles while the fixture tree is live. PID enumeration
    // after Stop cannot tell whether the original process actually settled.
    for trial in 0..7 {
        stop_trial(trial, false);
    }
    for trial in 7..14 {
        killed_host_trial(trial);
    }
    for trial in 14..20 {
        stop_trial(trial, true);
    }
}

pub(crate) fn native_handles(pids: BTreeSet<u32>) -> Vec<std::os::windows::io::OwnedHandle> {
    assert!(
        pids.len() >= 3,
        "fixture must be a CLI, child and grandchild"
    );
    pids.into_iter().map(fixture_process_handle).collect()
}

pub(crate) fn fixture_process_handle(pid: u32) -> std::os::windows::io::OwnedHandle {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

    // SAFETY: this only takes a wait handle for a witnessed fixture
    // member. It does not grant termination rights or signal a PID.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    assert!(!handle.is_null(), "open fixture member {pid}");
    unsafe { OwnedHandle::from_raw_handle(handle) }
}

fn require_handles_signalled(handles: &[std::os::windows::io::OwnedHandle], trial: u8) {
    require_handles_signalled_until(handles, Instant::now() + Duration::from_secs(5), trial);
}

pub(crate) fn require_handles_signalled_until(
    handles: &[std::os::windows::io::OwnedHandle],
    deadline: Instant,
    trial: u8,
) {
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    for handle in handles {
        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as u32;
        // SAFETY: an owned wait handle remains live throughout this call.
        assert_eq!(
            unsafe { WaitForSingleObject(handle.as_raw_handle(), remaining) },
            WAIT_OBJECT_0,
            "fixture process survived trial {trial}",
        );
    }
}

fn stop_trial(trial: u8, deny: bool) {
    let temp = tempfile::tempdir().unwrap();
    let role = if deny {
        "children-approval"
    } else {
        "children"
    };
    let policy = |_: TurnKey| Ok(prepare(temp.path(), role));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    assert_eq!(
        request(&mut host, 9, start_body(2)).unwrap()["status"],
        "turn"
    );
    wait_for_event(&mut host, |host| text_seen(host, 2, "children ready"));
    let handles = native_handles(native_members(&host, 2));
    if deny {
        wait_for_event(&mut host, |host| turn(host, 2).approval.is_some());
        let id = turn(&host, 2).approval.as_ref().unwrap().id;
        assert!(
            request(
                &mut host,
                10,
                json!({"decide_permission":{
                    "conversation_id":identity(1),"click_id":identity(2),
                    "permission_id":id,"choice_id":"deny"
                }})
            )
            .is_none()
        );
        wait_for_event(&mut host, |host| text_seen(host, 2, "denied"));
        assert!(!temp.path().join("denied-canary.txt").exists());
    }
    request(&mut host, 11, stop_body(2)).unwrap();
    wait_for_event(&mut host, |host| host.settled());
    assert_eq!(turn(&host, 2).snapshot.stop_status, StopStatus::Stopped);
    require_handles_signalled(&handles, trial);
}

fn owner_loss_fixture(output: &mut impl Write) {
    let root = std::env::current_dir().unwrap();
    let policy = |_: TurnKey| Ok(prepare(&root, "children"));
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    request(&mut host, 9, start_body(2)).unwrap();
    wait_for_event(&mut host, |host| text_seen(host, 2, "children ready"));
    writeln!(output, "{}", json!(native_members(&host, 2))).unwrap();
    output.flush().unwrap();
    // The test ends this host without running its Rust destructors.
    loop {
        thread::park();
    }
}

pub(super) fn fixture_permission(
    _: &PermissionContext,
    query: PermissionQuery,
) -> Result<PermissionReview, Refusal> {
    use airk_core::agent_assist::settings::workbench_permissions::AgentPermissionPolicy;
    let policy = AgentPermissionPolicy {
        agent: query.agent,
        settings_revision: "fixture-revision".into(),
        saved_level: None,
        full_access_acknowledged: false,
    };
    let supported: Vec<_> = acp::admitted_modes(query.agent.id())
        .iter()
        .filter_map(|mode| match mode {
            EditMode::FullAccess => Some(PermissionLevel::FullAccess),
            EditMode::Automatic => Some(PermissionLevel::Automatic),
            EditMode::AskBeforeEditing => Some(PermissionLevel::AskBeforeEditing),
            EditMode::ReadOnly => None,
        })
        .collect();
    Ok(policy.review(query.draft, &supported))
}

fn publication_binding(scope: &Value, origin: &QualifiedOrigin) -> Value {
    json!({"scope":scope,"publication_vector":{
        "authority":Sha256Digest::from_bytes([0x61; 32]),
        "observed_from_unix_ms":100,"observed_to_unix_ms":110,
        "members":[{"index_id":origin.index_id,"publication":origin.publication}]
    }})
}

fn composed_draft(root: &Path) -> Value {
    let (scope, origin, _) = snapshot("fixture prompt", FIXTURE_ROUTE);
    json!({"prepare_turn":{
        "conversation_id":identity(1),
        "draft":{
            "revision":identity(89),"read_scope_id":scope.selection.scope_identity,
            "destination":FIXTURE_ROUTE,"prompt":"fixture prompt","history":[],"skill":null,
            "context_enabled":true,"attachment_budget_bytes":null,"evidence":[{
                "id":identity(88),"origin":origin,"lines":null,"original_text":"fixture packet\r\nRésumé 🔎",
                "edit":"original","removed":false,"pinned":true,
            }],
        },
        "viewed_revision":identity(89),"captured_scope":scope,"adapter_id":"claude",
        "preview_binding":publication_binding(&json!(scope), &origin),
        "working_directory":root,"history":{"kind":"fresh"},"turn_kind":"work",
        "edit_mode":"ask_before_editing",
    }})
}

fn prepared_claim(preview: &Value, scope: &Value) -> Value {
    let mut current = preview["preview_binding"].clone();
    current["scope"] = scope.clone();
    current["publication_vector"]["observed_from_unix_ms"] = json!(200);
    current["publication_vector"]["observed_to_unix_ms"] = json!(210);
    json!({"workbench_admission_claim":{"prepared":{
        "conversation_id":identity(1),"click_id":identity(2),
        "packet_id":preview["result"]["outcome"]["request"]["packet_id"],
        "current_scope":scope,"preview_binding":preview["preview_binding"],"current_binding":current,
    }}})
}

fn fixture_preview_binding(
    input: &WorkbenchPrepareTurn,
) -> Result<WorkbenchAdmissionBinding, Refusal> {
    if !matches!(input.adapter_id.as_str(), "claude" | "codex") {
        return Err("workbench_route_unavailable");
    }
    let root = Path::new(&input.working_directory)
        .canonicalize()
        .map_err(|_| "workbench_route_unavailable")?;
    let root = root
        .to_str()
        .ok_or("workbench_route_unavailable")?
        .to_owned();
    Ok(WorkbenchAdmissionBinding {
        adapter_id: input.adapter_id.clone(),
        adapter_version: "fixture/1".into(),
        executable: std::env::current_exe().unwrap().display().to_string(),
        destination: FIXTURE_ROUTE.into(),
        working_directory: root.clone(),
        intended_write_folder: Some(root),
        history: History::Fresh,
        turn_kind: TurnKind::Work,
        effective_edit_mode: EditMode::AskBeforeEditing,
        permission_revision: None,
    })
}

fn role_review_reply(prompt: &str, items: &[Value]) -> String {
    let carries = |path: &str| {
        items.iter().any(|item| {
            item["origin"]["source_relative_path"] == path
                && !item["text"].as_str().unwrap_or_default().is_empty()
        })
    };
    match prompt {
        "Compare the remedies and identify who can decide." => {
            assert!(carries("export-contract.docx"));
            "I recommend restoring omission. The writer currently includes every scene. The alternative changes the contract and needs the product owner's approval.".into()
        }
        "Revise the guide's claim and show its source." => {
            assert!(carries("export-contract.docx"));
            "Section 4 requires Manuscript DOCX exports to omit Cut scenes. State the contract requirement and cite the observed run separately. Archive still needs its own evidence.".into()
        }
        "Review the v2 candidate against the workbook definition and run the exporter checks." => {
            assert!(carries("Payments.xlsx") && carries("reviews/candidate-v2.rs"));
            exporter_test_log()
        }
        "Inspect the earlier two-scene worksheet and the exported DOCX." => {
            assert!(carries("runs/qa-17.md") && carries("out/manuscript-old.docx"));
            "The earlier worksheet records BLUE HARBOR and AMBER LANTERN in the DOCX. The earlier output includes the Cut scene. Archive has a separate format and was outside this check.".into()
        }
        "Compare the patched retest report with its recorded activity." => {
            assert!(carries("runs/retest-exit-zero.md"));
            "The retest report says BLUE HARBOR is present and AMBER LANTERN is absent. The activity lists exit 0 and a read of the patched DOCX, with no sentinel observations attached.".into()
        }
        other => panic!("Unexpected role fixture prompt: {other}"),
    }
}

fn exporter_test_log() -> String {
    use sha2::{Digest, Sha256};
    let root = std::env::current_dir().unwrap().canonicalize().unwrap();
    let registered = PathBuf::from(std::env::var_os("AIRK_TEST_ROLE_ROOT").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(root, registered);
    let input = root.join("checks/test_csv_export.py");
    assert_eq!(
        std::fs::read(&input).unwrap(),
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/workbench-v2/workspace/exporter/checks/test_csv_export.py"
        ))
    );
    let python = PathBuf::from(std::env::var_os("AIRK_TEST_UI_PYTHON").unwrap());
    assert!(python.is_absolute());
    let digest = |file: &str| {
        format!(
            "{:x}",
            Sha256::digest(std::fs::read(root.join(file)).unwrap())
        )
    };
    let writer = digest("src/csv.rs");
    let candidate = digest("reviews/candidate-v2.rs");
    let result = Command::new(python)
        .current_dir(&root)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .args(["-m", "unittest", "discover", "-s", "checks", "-v"])
        .output()
        .unwrap();
    let output = String::from_utf8(result.stderr)
        .unwrap()
        .replace("\r\n", "\n");
    let exit = result.status.code().unwrap();
    assert_eq!(exit, 0, "{output}");
    let passed = output
        .lines()
        .filter(|line| line.ends_with(" ... ok"))
        .count();
    assert_eq!(passed, 6, "{output}");
    assert!(
        output
            .lines()
            .any(|line| line.starts_with("Ran 6 tests in "))
    );
    assert_eq!(writer, digest("src/csv.rs"));
    assert_eq!(candidate, digest("reviews/candidate-v2.rs"));
    let log = format!(
        "Exporter test log\nCommand: python -m unittest discover -s checks -v\nExit {exit} · {passed} passed\nTested src/csv.rs SHA-256 {writer}\nCandidate reviews/candidate-v2.rs SHA-256 {candidate}\n\n{output}"
    );
    let relative = "reviews/exporter-tests.txt";
    std::fs::write(root.join(relative), log).unwrap();
    format!(
        "The v2 candidate uses the bank posting date. The six exporter checks passed on the v1 writer. They did not exercise the candidate or the importer.\nRun log: {relative} · SHA-256 {}",
        digest(relative)
    )
}

#[cfg(all(windows, debug_assertions))]
#[test]
#[ignore = "invoked only as the installed role fixture CLI"]
fn role_case_producer() -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    let installed_image = std::env::current_exe()?.canonicalize()?;
    let state = PathBuf::from(
        std::env::var_os("AIRK_TEST_SCOPE_BROWSER_CONTROL")
            .context("private case fixture state")?,
    );
    let root = state.parent().context("I4 install root")?;
    let root = airk_process::user_folders::select_i4_fixture_root(root, |root| {
        let control = root.join("state");
        let discover = || {
            crate::install::read(
                &root.join("install-pointer/current.json"),
                |signing, images| {
                    airk_ipc::install_reader::verify_i4_fixture_images(root, signing, images)
                        .map_err(|error| ("installation_unverified".into(), error.to_string()))
                },
            )
        };
        let crate::install::Discovery::Verified(verified) = discover() else {
            anyhow::bail!("unverified case fixture installation");
        };
        ensure!(
            verified.airkctl.canonicalize()? == installed_image
                && Path::new(&verified.record.locations.state).canonicalize()?
                    == control.canonicalize()?,
            "unexpected case fixture image or state"
        );
        Ok(root.to_owned())
    })?;
    let control = root.join("state");
    let mut input = std::fs::File::open(root.join("tmp/role-case-input.json"))?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let pointer = root.join("install-pointer/current.json");
    let owner = root.to_owned();
    let status = crate::install::with_fixture_discovery(
        move || {
            crate::install::read(&pointer, |signing, images| {
                airk_ipc::install_reader::verify_i4_fixture_images(&owner, signing, images)
                    .map_err(|error| ("installation_unverified".into(), error.to_string()))
            })
        },
        || {
            let mut io = crate::cli::Io {
                stdin: &mut input,
                stdout: &mut stdout,
                stderr: &mut stderr,
                full_responses: true,
                read_attempt: None,
                window: None,
            };
            crate::cli::run(
                [
                    "airk",
                    "--service-runtime-dir",
                    control.to_str().unwrap(),
                    "--output",
                    "json",
                    "case",
                    "run",
                ]
                .into_iter()
                .map(Into::into)
                .collect(),
                &mut io,
            )
        },
    );
    ensure!(
        status == 0,
        "case run refused: {}",
        String::from_utf8_lossy(&stderr)
    );
    let receipt: Value = serde_json::from_slice(&stdout)?;
    ensure!(
        receipt["status"] == "recorded",
        "case run did not return a recording"
    );
    std::fs::write(
        root.join("tmp/role-case-run.json"),
        serde_json::to_vec(&receipt)?,
    )?;
    Ok(())
}

pub(super) async fn pause_browser_claim_reply() -> anyhow::Result<()> {
    let Some(directory) = std::env::var_os("AIRK_TEST_WB_CLAIM_BARRIER").map(PathBuf::from) else {
        return Ok(());
    };
    let directory = directory.canonicalize()?;
    anyhow::ensure!(directory.starts_with(std::env::temp_dir().canonicalize()?));
    if !directory.join("armed").try_exists()? {
        return Ok(());
    }
    std::fs::write(directory.join("held"), b"prepared")?;
    tokio::time::timeout(airk_ipc::workbench::HELPER_FRAME_DEADLINE, async {
        let mut probe = tokio::time::interval(Duration::from_millis(20));
        while !directory.join("continue").try_exists()? {
            probe.tick().await;
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;
    Ok(())
}

#[test]
#[ignore = "launched by the live Scope management fixture"]
fn scope_owner_subprocess() -> anyhow::Result<()> {
    use airk_core::service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION};
    use airk_ipc::{endpoint, workbench::HELPER_FRAME_DEADLINE};

    let browser_root = std::env::var_os("AIRK_TEST_SCOPE_BROWSER_CONTROL").map(PathBuf::from);
    #[cfg(debug_assertions)]
    let recording_fixture = if browser_root.is_some()
        && (std::env::var_os("AIRK_TEST_UI_PARITY_ROLE_TURNS").is_some()
            || std::env::var_os("AIRK_TEST_SCOPE_RECORD_ACTIVITY").is_some())
    {
        use anyhow::Context;
        let control = browser_root.as_ref().context("private fixture state")?;
        let root = control.parent().context("private fixture install")?;
        Some(airk_process::user_folders::select_i4_fixture_root(
            root,
            |root| {
                let pointer = root.join("install-pointer/current.json");
                let crate::install::Discovery::Verified(verified) =
                    crate::install::read(&pointer, |signing, images| {
                        airk_ipc::install_reader::verify_i4_fixture_images(root, signing, images)
                            .map_err(|error| ("installation_unverified".into(), error.to_string()))
                    })
                else {
                    anyhow::bail!("role fixture recording installation unverified");
                };
                anyhow::ensure!(
                    verified.airkctl.canonicalize()? == std::env::current_exe()?.canonicalize()?
                        && Path::new(&verified.record.locations.state).canonicalize()?
                            == control.canonicalize()?,
                    "recording needs its own installed fixture helper and state"
                );
                Ok(verified)
            },
        )?)
    } else {
        None
    };
    let channel = if browser_root.is_some() {
        OwnerChannel::BrowserHelper
    } else {
        OwnerChannel::Fixture(OwnerKind::VscodePanel)
    };
    let mut host =
        Host::with_channel(channel, &pending_packet_owner).map_err(anyhow::Error::msg)?;
    let scratch = tempfile::tempdir()?;
    let graphical_root = browser_root
        .clone()
        .or_else(|| std::env::var_os("AIRK_TEST_SCOPE_EDITOR_CONTROL").map(PathBuf::from));
    host.help_root = Some(
        graphical_root
            .clone()
            .unwrap_or_else(|| scratch.path().to_owned()),
    );
    host.permission_reader = if std::env::var_os("AIRK_TEST_UI_PARITY_PERMISSIONS").is_some() {
        let root = graphical_root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("a graphical fixture needs its isolated service"))?
            .canonicalize()?;
        anyhow::ensure!(
            root.starts_with(std::env::temp_dir().canonicalize()?) && root.ends_with("i4/state"),
            "graphical permission reader requires the disposable I4 service"
        );
        PermissionContext::read_owner_permission
    } else {
        fixture_permission
    };

    // This test owner never probes the user's installed clients or credentials.
    host.picker = || {
        ["claude", "codex"]
            .into_iter()
            .map(
                |adapter| crate::contract::workbench_owner::WorkbenchClientCapability {
                    permission: None,
                    vendor_version: None,
                    adapter_id: adapter.into(),
                    adapter_version: "fixture/1".into(),
                    destination: FIXTURE_ROUTE.into(),
                    executable: std::env::current_exe()
                        .ok()
                        .map(|p| p.display().to_string()),
                    available: true,
                    edit_modes: vec![EditMode::AskBeforeEditing],
                    status_label: Some("Isolated fixture".into()),
                    write_root_enforced: false,
                    children_available: false,
                    billing: crate::contract::workbench_owner::WorkbenchBilling::Unknown,
                },
            )
            .collect()
    };
    host.preview_adapter = PreviewAdapter {
        binding: fixture_preview_binding,
        launch: |binding| {
            let scenario = if std::env::var_os("AIRK_TEST_UI_PARITY_ROLE_TURNS").is_some() {
                "role-review-child"
            } else {
                "scope-owner-child"
            };
            let mut launch = prepare(Path::new(&binding.working_directory), scenario).launch;
            if scenario == "role-review-child"
                && let Ok(python) = std::env::var("AIRK_TEST_UI_PYTHON")
                && let Ok(folder) = std::env::var("AIRK_TEST_SCOPE_BROWSER_FOLDER")
            {
                launch
                    .environment
                    .insert("AIRK_TEST_UI_PYTHON".into(), python);
                launch
                    .environment
                    .insert("AIRK_TEST_ROLE_ROOT".into(), folder);
            }
            Ok(launch)
        },
    };
    let Some(root) = browser_root else {
        #[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
        if std::env::var_os("AIRK_TEST_UI_EDITOR_RECORDING").is_some() {
            use crate::workbench::broker::recording_fixture::PinnedFixture;
            use anyhow::{Context, ensure};
            let root = graphical_root
                .as_deref()
                .context("missing editor fixture state")?;
            let fixture = PinnedFixture::admit(root)?;
            let peer = matched_pipe_peer(
                pipe_server(&std::io::stdin()),
                pipe_server(&std::io::stderr()),
            )
            .context("editor recording needs one launcher for both pipes")?;
            let owner = airk_process::client_owner::observe()?;
            let handle = owner
                .windows_launcher(peer)
                .context("editor recording launcher is not the parent")?;
            fixture.require_launcher(handle)?;
            ensure!(!owner.exited(), "editor recording launcher is unavailable");
            host.recording = Recorder::start_pinned_editor(host.owner_id, peer, fixture)
                .map(Some)
                .ok_or(RecordingRefusal::RecordingPeerUnverified);
            ensure!(
                serve(std::io::stdin(), std::io::stderr(), &mut host, || !owner
                    .exited())
                    == 0,
                "installed editor recording owner failed"
            );
            return Ok(());
        }
        anyhow::ensure!(
            std::env::var_os("AIRK_TEST_UI_PARITY_ROLE_TURNS").is_none()
                && std::env::var_os("AIRK_TEST_SCOPE_RECORD_ACTIVITY").is_none(),
            "private recording state required"
        );
        assert_eq!(
            serve(std::io::stdin(), std::io::stderr(), &mut host, || true),
            0
        );
        return Ok(());
    };
    let project = std::env::var("AIRK_TEST_SCOPE_BROWSER_PROJECT")?.parse()?;
    let working_directory = std::env::var("AIRK_TEST_SCOPE_BROWSER_FOLDER")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let health = airk_ipc::control::request_once(&root, ControlMethod::Health, env!("CARGO_PKG_VERSION"), None).await?;
        let ControlResponse::Health { observation } = health else { anyhow::bail!("fixture health refused") };
        host.permission_instance = Some(observation.instance);
        let address = endpoint::endpoint(&root, "control")?;
        let mut stream = endpoint::connect(&address).await?;
        endpoint::write_message(&mut stream, &ControlRequest {
            protocol: PROTOCOL_VERSION,
            expected_instance: Some(observation.instance),
            method: ControlMethod::WorkbenchRegisterHelper { project: Some(project), working_directory, owner_id: host.owner_id },
        }, HELPER_FRAME_DEADLINE).await?;
        let response: Option<ControlResponse> = endpoint::read_message(&mut stream, HELPER_FRAME_DEADLINE).await?;
        anyhow::ensure!(matches!(response, Some(ControlResponse::WorkbenchHelperRegistered { project: bound, .. }) if bound == project), "fixture registration refused");
        #[cfg(debug_assertions)]
        if let Some(installed) = recording_fixture {
            host.recording = Recorder::start_browser_fixture(host.owner_id, root.clone(), observation.instance, installed)
                .map(Some).ok_or(RecordingRefusal::RecordingPeerUnverified);
        }
        super::browser::serve(stream, host, || true, || {
            eprintln!("scope-browser-helper-ready");
            Ok(())
        }).await
    })
}

#[test]
fn permission_revision_changed_after_preview_refuses_send_and_legacy_draft_cannot_weaken_saved_ask()
{
    let root = tempfile::tempdir().unwrap();
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    host.preview_adapter = PreviewAdapter {
        binding: fixture_preview_binding,
        launch: |_| panic!("stale policy launched an agent"),
    };
    hello(&mut host, "vscode_panel");
    let draft = composed_draft(root.path());
    let scope = &draft["prepare_turn"]["captured_scope"];
    let preview = request(&mut host, 9, draft.clone()).unwrap();
    assert_eq!(
        preview["binding"]["permission_revision"],
        "fixture-revision"
    );
    assert_eq!(
        request(&mut host, 10, prepared_claim(&preview, scope)).unwrap()["status"],
        "workbench_admission_held"
    );
    host.permission_reader = |host, query| {
        let mut review = fixture_permission(host, query)?;
        review.policy.settings_revision = "changed".into();
        review.policy.saved_level = Some(PermissionLevel::AskBeforeEditing);
        Ok(review)
    };
    let mut send = start_body(2);
    send["send"]["packet"] = preview["result"]["outcome"]["request"].clone();
    assert_eq!(
        request(&mut host, 11, send).unwrap()["code"],
        "settings_revision_changed"
    );
    let mut legacy = draft;
    legacy["prepare_turn"]["edit_mode"] = json!("automatic");
    assert_eq!(
        request(&mut host, 12, legacy).unwrap()["code"],
        "workbench_edit_mode_unavailable"
    );
    assert!(host.turns.is_empty());
}

#[test]
fn refresh_keeps_retained_evidence_and_shows_which_citation_changed() {
    let root = tempfile::tempdir().unwrap();
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    host.preview_adapter = PreviewAdapter {
        binding: fixture_preview_binding,
        launch: |_| panic!("refresh must not dispatch"),
    };
    hello(&mut host, "vscode_panel");
    let mut draft = composed_draft(root.path());
    let initial = request(&mut host, 9, draft.clone()).unwrap();
    assert!(initial.get("evidence_warnings").is_none());
    let member = &mut draft["prepare_turn"]["preview_binding"]["publication_vector"]["members"][0];
    member["state"] = json!("unpublished");
    member.as_object_mut().unwrap().remove("publication");
    let result = request(&mut host, 10, draft).unwrap();
    assert_eq!(result["status"], "turn_prepared", "{result}");
    let original = initial
        .pointer("/result/outcome/request/attachment_utf8")
        .unwrap();
    assert!(original.as_str().unwrap().contains("Résumé 🔎"));
    assert_eq!(
        result.pointer("/result/outcome/request/attachment_utf8"),
        Some(original)
    );
    assert_eq!(
        result["evidence_warnings"],
        json!([{"item_id":identity(88),"status":"changed"}])
    );
    assert!(host.turns.is_empty());
}

#[test]
fn preview_claim_and_send_keeps_the_exact_cli_attachment() {
    assert_preview_and_send(OwnerKind::VscodePanel, "vscode_panel", "window");
}

#[test]
fn browser_feedback_owner_reuses_form_and_prepare_but_refuses_panel_submit() {
    let mut helper =
        Host::with_channel(OwnerChannel::BrowserHelper, &pending_packet_owner).unwrap();
    hello(&mut helper, "browser_page");
    let form = request(&mut helper, 1, json!({"feedback_form":{}})).unwrap();
    assert_eq!(form["status"], "feedback_form");
    let draft = json!({"kind":"feedback","title":"Report sample", "fields":["Workbench","Preserves <sample> text.","Café",""],"include_diagnostics":false});
    let mut prepared = request(&mut helper, 2, json!({"feedback_prepare":draft})).unwrap();
    assert_eq!(prepared["status"], "feedback_prepared");
    let address = json!({"review_id":prepared["review"]["review_id"]});
    assert_eq!(
        request(&mut helper, 3, json!({"feedback_submit":{"review_id":address["review_id"], "duplicate_risk_digest":null}})).unwrap()["code"],
        "feedback_owner_unverified"
    );
    assert_eq!(request(&mut helper, 7, json!({"feedback_request_review":{"review_id":address["review_id"],"duplicate_risk_digest":null}})).unwrap()["code"],"workbench_invalid_request");
    let mut flagged = draft.clone();
    flagged["title"] = json!("password: fixture-value");
    let mut redacted = request(&mut helper, 4, json!({"feedback_prepare":flagged})).unwrap();
    assert_eq!(
        request(&mut helper, 5, json!({"feedback_request_review":address})).unwrap()["code"],
        "feedback_review_stale"
    );
    let redacted_id = redacted["review"]["review_id"].clone();
    assert_eq!(
        request(
            &mut helper,
            6,
            json!({"feedback_request_review":{"review_id":redacted_id}})
        )
        .unwrap()["code"],
        "feedback_redacted"
    );
    assert!(prepared["review"]["prefill_url"].is_null());
    assert!(redacted["review"]["prefill_url"].is_null());
    assert!(!redacted.to_string().contains("fixture-value"));
    // The host mints fresh review IDs. Normalize only these two identities in the retained cases.
    prepared["review"]["review_id"] = json!(identity(2));
    redacted["review"]["review_id"] = json!(identity(3));
    let fixture = json!({"form":form, "draft":draft, "prepared":prepared, "redacted":redacted});
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/browser_feedback_owner_cases.json");
    if std::env::var("AIRK_WRITE_BROWSER_FEEDBACK_CASES").as_deref() == Ok("1") {
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&fixture).unwrap()),
        )
        .unwrap();
    }
    assert_eq!(
        fixture,
        serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()
    );
}

#[test]
fn profile_skills_owner_transport_matches_browser_editor_and_console_on_the_same_folder() {
    use crate::agents::skills::{self, Profiles};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("state");
    let home = temp.path().join("profile");
    for dir in [&root, &home] {
        airk_ipc::endpoint::create_root(dir).unwrap();
    }
    let profiles = Profiles::isolated(home.clone());
    let expected = serde_json::to_value(
        skills::inventory(
            &profiles,
            &root,
            AgentCli::Gemini,
            crate::workbench::skill_executable,
        )
        .unwrap(),
    )
    .unwrap();
    let row = expected["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["skill"] == "airk-workbench-search")
        .unwrap();
    let change = json!({"action":"install","agent":"gemini","skill":row["skill"],"expected_revision":row["revision"]});
    let mut owners = Vec::new();
    for (kind, label) in [
        (OwnerKind::BrowserPage, "browser_page"),
        (OwnerKind::VscodePanel, "vscode_panel"),
        (OwnerKind::TerminalConsole, "terminal_console"),
    ] {
        let channel = match kind {
            OwnerKind::BrowserPage => OwnerChannel::BrowserHelper,
            _ => OwnerChannel::Fixture(kind),
        };
        let mut host = Host::with_channel(channel, &pending_packet_owner).unwrap();
        host.help_root = Some(root.clone());
        host.isolated_profiles = Some(profiles.clone());
        hello(&mut host, label);
        assert_eq!(
            request(&mut host, 1, json!({"change_skill":change})).unwrap()["skill_error"]["code"],
            "workbench_skill_revision_changed"
        );
        let result = request(&mut host, 2, json!({"review_skills":{"agent":"gemini"}})).unwrap();
        assert_eq!(result["inventory"], expected);
        owners.push(host);
    }
    let live = request(&mut owners[0], 3, json!({"change_skill":change})).unwrap();
    assert_eq!(live["status"], "skills_reviewed");
    let current = serde_json::to_value(
        skills::inventory(
            &profiles,
            &root,
            AgentCli::Gemini,
            crate::workbench::skill_executable,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(live["inventory"], current);
    for host in &mut owners[1..] {
        assert_eq!(
            request(host, 4, json!({"change_skill":change})).unwrap()["skill_error"]["code"],
            "workbench_skill_revision_changed"
        );
        assert_eq!(
            request(host, 5, json!({"review_skills":{"agent":"gemini"}})).unwrap()["inventory"],
            current
        );
    }
    assert!(
        home.join(".gemini/skills/airk-workbench-search/SKILL.md")
            .is_file()
    );
}

#[test]
fn browser_helper_refuses_recording_and_sends_the_exact_frozen_attachment() {
    assert_preview_and_send(OwnerKind::BrowserPage, "browser_page", "admin");
}

fn assert_preview_and_send(kind: OwnerKind, wire_kind: &str, selection_owner: &str) {
    use crate::contract::workbench_owner::WorkbenchOwnerReply;

    let root = tempfile::tempdir().unwrap();
    let channel = match kind {
        OwnerKind::BrowserPage => OwnerChannel::BrowserHelper,
        _ => OwnerChannel::Fixture(kind),
    };
    let mut host = Host::with_channel(channel, &pending_packet_owner).unwrap();
    host.permission_reader = fixture_permission;
    host.preview_adapter = PreviewAdapter {
        binding: fixture_preview_binding,
        launch: |binding| Ok(prepare(Path::new(&binding.working_directory), "preview-echo").launch),
    };
    hello(&mut host, wire_kind);
    let mut draft = composed_draft(root.path());
    draft["prepare_turn"]["captured_scope"]["selection"]["owner"] = json!(selection_owner);
    draft["prepare_turn"]["preview_binding"]["scope"] =
        draft["prepare_turn"]["captured_scope"].clone();
    let scope = &draft["prepare_turn"]["captured_scope"];
    let preview = request(&mut host, 9, draft.clone()).unwrap();
    assert_eq!(preview["status"], "turn_prepared");
    let _: WorkbenchOwnerReply =
        serde_json::from_value(reply(identity(9), preview.clone())).unwrap();
    assert_eq!(preview["billing"], "unknown");
    let packet = &preview["result"]["outcome"]["request"];
    let attachment = packet["attachment_utf8"].as_str().unwrap();
    assert_eq!(
        attachment.as_bytes(),
        snapshot("fixture prompt", FIXTURE_ROUTE)
            .2
            .attachment_bytes()
    );
    assert_eq!(
        preview["result"]["outcome"]["receipt"]["attachment_bytes"],
        attachment.len()
    );
    host.tick(Instant::now());
    assert!(host.turns.is_empty(), "Prepare admitted a vendor turn");

    let mut send = start_body(2);
    send["send"]["packet"] = packet.clone();
    assert_eq!(
        request(&mut host, 10, send.clone()).unwrap()["code"],
        BINDING_MISMATCH
    );
    let claim = prepared_claim(&preview, scope);
    assert_eq!(
        request(&mut host, 11, claim.clone()).unwrap()["status"],
        "workbench_admission_held"
    );
    assert_eq!(
        request(&mut host, 12, claim).unwrap()["code"],
        BINDING_MISMATCH
    );
    assert!(host.turns.is_empty(), "claim started a vendor turn");
    let sent = request(&mut host, 13, send).unwrap();
    if kind == OwnerKind::BrowserPage {
        let turn = &host.turns[&(identity(1), identity(2))];
        assert!(matches!(
            turn.recorded,
            Err(RecordingRefusal::RecordingPeerUnverified)
        ));
        assert!(host.recording_claims.is_empty());
        assert_eq!(sent["turn"]["phase"], "admitted");
    }
    assert_eq!(
        sent["turn"]["receipt"]["packet_sha256"],
        packet["packet_sha256"]
    );
    assert_eq!(sent["turn"]["receipt"]["packet_id"], packet["packet_id"]);
    wait_for_event(&mut host, |host| text_seen(host, 2, attachment));
    let original_cwd = host.turns[&(identity(1), identity(2))].cwd.clone();
    assert_eq!(original_cwd, root.path().canonicalize().unwrap());
    let owner = host.owner_id;
    let revoked = request(
        &mut host,
        14,
        json!({"workbench_admission_claim":{"scope_changed":{
            "owner_generation": owner, "conversation_id": identity(1)
        }}}),
    )
    .unwrap();
    assert_eq!(revoked["status"], "workbench_admission_revoked");
    assert_eq!(host.turns[&(identity(1), identity(2))].cwd, original_cwd);
    let read = request(
        &mut host,
        15,
        json!({"read":{
            "conversation_id":identity(1),"click_id":identity(2)
        }}),
    )
    .unwrap();
    assert_eq!(read["turn"]["receipt"], sent["turn"]["receipt"]);
    let _: WorkbenchOwnerReply = serde_json::from_value(reply(identity(15), read)).unwrap();
    request(&mut host, 16, stop_body(2)).unwrap();
    wait_for_event(&mut host, |host| host.settled());
}

#[test]
fn blocked_prepare_and_scope_change_discard_old_previews_without_a_launch() {
    let root = tempfile::tempdir().unwrap();
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    host.preview_adapter = PreviewAdapter {
        binding: fixture_preview_binding,
        launch: |_| panic!("a preparation invoked the adapter launcher"),
    };
    hello(&mut host, "vscode_panel");
    let draft = composed_draft(root.path());
    let scope = &draft["prepare_turn"]["captured_scope"];
    let first = request(&mut host, 9, draft.clone()).unwrap();
    let mut changed_scope = scope.clone();
    changed_scope["selection"]["catalog_revision"] = json!(2);
    assert_eq!(
        request(&mut host, 10, prepared_claim(&first, &changed_scope)).unwrap()["code"],
        "workbench_scope_changed"
    );
    let mut stale = draft.clone();
    stale["prepare_turn"]["viewed_revision"] = json!(identity(92));
    let blocked = request(&mut host, 11, stale).unwrap();
    assert_eq!(blocked["result"]["outcome"]["reason"], "stale_preview");
    assert_eq!(
        request(&mut host, 12, prepared_claim(&first, scope)).unwrap()["code"],
        BINDING_MISMATCH
    );
    let current = request(&mut host, 13, draft.clone()).unwrap();
    let owner = host.owner_id;
    assert_eq!(
        request(
            &mut host,
            14,
            json!({"workbench_admission_claim":{"scope_changed":{
                "owner_generation":owner,"conversation_id":identity(1)
            }}})
        )
        .unwrap()["status"],
        "workbench_admission_revoked"
    );
    assert_eq!(
        request(&mut host, 15, prepared_claim(&current, scope)).unwrap()["code"],
        BINDING_MISMATCH
    );

    let fresh = request(&mut host, 16, draft.clone()).unwrap();
    let mut replacement = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    hello(&mut replacement, "vscode_panel");
    assert_eq!(
        request(&mut replacement, 17, prepared_claim(&fresh, scope)).unwrap()["code"],
        BINDING_MISMATCH
    );
    assert!(host.turns.is_empty() && replacement.turns.is_empty());
}

#[test]
fn unverified_and_unpublished_at_admission_have_distinct_warnings() {
    let root = tempfile::tempdir().unwrap();
    for (state, expected) in [
        ("unobserved", "could_not_verify"),
        ("unpublished", "changed"),
    ] {
        let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
        host.permission_reader = fixture_permission;
        host.preview_adapter = PreviewAdapter {
            binding: fixture_preview_binding,
            launch: |_| panic!("A refused observation reached the agent"),
        };
        hello(&mut host, "vscode_panel");
        let draft = composed_draft(root.path());
        let scope = &draft["prepare_turn"]["captured_scope"];
        let preview = request(&mut host, 9, draft.clone()).unwrap();
        assert_eq!(preview["result"]["outcome"]["status"], "ready");
        let mut claim = prepared_claim(&preview, scope);
        let member = &mut claim["workbench_admission_claim"]["prepared"]["current_binding"]["publication_vector"]
            ["members"][0];
        member["state"] = json!(state);
        member.as_object_mut().unwrap().remove("publication");
        let warning = request(&mut host, 10, claim.clone()).unwrap();
        assert_eq!(warning["status"], "snapshot_warning");
        assert_eq!(
            warning["sources"],
            json!([{"index_id":scope["index_ids"][0],"status":expected}])
        );
        claim["workbench_admission_claim"]["prepared"]["send_anyway"] = json!(true);
        assert_eq!(
            request(&mut host, 11, claim).unwrap()["status"],
            "workbench_admission_held"
        );
        assert!(host.turns.is_empty());
    }
}

#[test]
fn native_admission_warns_about_a_changed_member_before_dispatch() {
    use airk_core::{evidence::RevisionEnvelope, identity::RevisionToken};

    let root = tempfile::tempdir().unwrap();
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    host.permission_reader = fixture_permission;
    host.preview_adapter = PreviewAdapter {
        binding: fixture_preview_binding,
        launch: |_| panic!("publication-only change invoked the launcher"),
    };
    hello(&mut host, "vscode_panel");

    let draft = composed_draft(root.path());
    let scope = &draft["prepare_turn"]["captured_scope"];
    let preview = request(&mut host, 9, draft.clone()).unwrap();
    assert_eq!(preview["result"]["outcome"]["status"], "ready");
    let (_, origin, _) = snapshot("fixture prompt", FIXTURE_ROUTE);
    let original = origin.publication;
    let published = RevisionEnvelope::new(
        original.collection.clone(),
        RevisionToken {
            incarnation: original.incarnation,
            generation: original.generation + 1,
            revision: Sha256Digest::from_bytes([0x82; 32]),
        },
    );
    let mut claim = prepared_claim(&preview, scope);
    claim["workbench_admission_claim"]["prepared"]["current_binding"]["publication_vector"]["members"]
        [0]["publication"] = json!(published);
    let warning = request(&mut host, 10, claim).unwrap();
    assert_eq!(warning["status"], "snapshot_warning");
    assert_eq!(
        warning["sources"],
        json!([{"index_id":scope["index_ids"][0],"status":"changed"}])
    );
    let mut send = start_body(2);
    send["send"]["packet"] = preview["result"]["outcome"]["request"].clone();
    assert_eq!(
        request(&mut host, 11, send).unwrap()["code"],
        BINDING_MISMATCH
    );
    assert!(host.turns.is_empty());
}

#[test]
fn confirmed_snapshot_with_the_same_packet_depends_on_the_remaining_claim_time() {
    let root = tempfile::tempdir().unwrap();
    for (delay_ms, expected) in [
        (0, "fixture_reached_launch"),
        (
            MAX_CLAIM_TTL_MS + 1,
            airk_core::workbench_admission::SEND_CLAIM_EXPIRED,
        ),
    ] {
        let missing_claim = AtomicBool::new(false);
        let admission = |key| {
            missing_claim.store(true, Ordering::Relaxed);
            pending_packet_owner(key)
        };
        let mut host = Host::new(OwnerKind::VscodePanel, &admission).unwrap();
        host.permission_reader = fixture_permission;
        host.preview_adapter = PreviewAdapter {
            binding: fixture_preview_binding,
            launch: |_| Err("fixture_reached_launch"),
        };
        hello(&mut host, "vscode_panel");
        let draft = composed_draft(root.path());
        let preview = request(&mut host, 9, draft.clone()).unwrap();
        let packet = &preview["result"]["outcome"]["request"];
        let mut claim = prepared_claim(&preview, &draft["prepare_turn"]["captured_scope"]);
        let prepared = &mut claim["workbench_admission_claim"]["prepared"];
        let member = &mut prepared["current_binding"]["publication_vector"]["members"][0];
        member["state"] = json!("unpublished");
        member.as_object_mut().unwrap().remove("publication");
        assert_eq!(
            request(&mut host, 10, claim.clone()).unwrap()["sources"][0]["status"],
            "changed"
        );
        claim["workbench_admission_claim"]["prepared"]["send_anyway"] = json!(true);
        let held_at = Instant::now();
        assert_eq!(
            request_at(&mut host, 11, claim, held_at).unwrap()["status"],
            "workbench_admission_held"
        );
        let send_at = held_at + Duration::from_millis(delay_ms);
        host.tick(send_at);
        let mut send = start_body(2);
        send["send"]["packet"] = packet.clone();
        assert_eq!(
            request_at(&mut host, 12, send.clone(), send_at).unwrap()["code"],
            expected
        );
        assert!(
            !missing_claim.load(Ordering::Relaxed),
            "An expired click must never fall through to native admission"
        );
        if delay_ms > MAX_CLAIM_TTL_MS {
            assert_eq!(
                request_at(&mut host, 13, send, send_at).unwrap()["code"],
                BINDING_MISMATCH
            );
            assert!(
                missing_claim.load(Ordering::Relaxed),
                "The expiry is reported only once"
            );
        }
        assert!(host.turns.is_empty());
    }
}

#[test]
fn missing_recording_peer_proof_refuses_preview_for_every_owner_kind() {
    let root = tempfile::tempdir().unwrap();
    for (kind, wire_kind) in [
        (OwnerKind::TerminalConsole, "terminal_console"),
        (OwnerKind::BrowserPage, "browser_page"),
        (OwnerKind::VscodePanel, "vscode_panel"),
    ] {
        let mut host = Host::new(kind, &pending_packet_owner).unwrap();
        hello(&mut host, wire_kind);
        host.recording = Err(RecordingRefusal::RecordingPeerProofUnavailable);
        host.preview_adapter = PreviewAdapter {
            binding: |_| panic!("peer-proof refusal must precede native preview binding"),
            launch: |_| panic!("peer-proof refusal must precede launch"),
        };
        let response = request(&mut host, 9, composed_draft(root.path())).unwrap();
        assert_eq!(response["status"], "refused");
        assert_eq!(response["code"], "recording_peer_proof_unavailable");
        assert!(host.turns.is_empty());
    }
}

#[test]
fn refused_refresh_invalidates_the_prior_ready_preview() {
    let root = tempfile::tempdir().unwrap();
    let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
    host.preview_adapter = PreviewAdapter {
        binding: fixture_preview_binding,
        launch: |_| panic!("refresh must not launch an adapter"),
    };
    hello(&mut host, "vscode_panel");
    let draft = composed_draft(root.path());
    let scope = &draft["prepare_turn"]["captured_scope"];
    for expected in [BINDING_MISMATCH, "workbench_route_unavailable"] {
        let old = request(&mut host, 9, draft.clone()).unwrap();
        assert_eq!(old["status"], "turn_prepared");
        let mut invalid = draft.clone();
        if expected == BINDING_MISMATCH {
            invalid["prepare_turn"]["draft"]["read_scope_id"] =
                json!(Sha256Digest::from_bytes([0x72; 32]));
        } else {
            invalid["prepare_turn"]["adapter_id"] = json!("unavailable-fixture");
        }
        assert_eq!(request(&mut host, 10, invalid).unwrap()["code"], expected);
        let confirm = prepared_claim(&old, scope);
        assert_eq!(
            request(&mut host, 11, confirm).unwrap()["code"],
            BINDING_MISMATCH
        );
    }
    assert!(host.turns.is_empty());
}

fn killed_host_trial(trial: u8) {
    let temp = tempfile::tempdir().unwrap();
    let mut owner = FixtureDescendant(
        Command::new(std::env::current_exe().unwrap())
            .args(FIXTURE_ARGS)
            .env(FIXTURE_ROLE, "owner-loss-fixture")
            .current_dir(temp.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let diagnostics = owner.0.stderr.take().unwrap();
    let (sender, receiver) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(diagnostics).read_line(&mut line);
        let _ = sender.send(line);
    });
    let pids = receiver.recv_timeout(Duration::from_secs(8)).unwrap();
    let handles = native_handles(serde_json::from_str(&pids).unwrap());
    owner.0.kill().unwrap();
    owner.0.wait().unwrap();
    require_handles_signalled(&handles, trial);
}

mod children_route;

fn isolated_permission(
    context: &PermissionContext,
    query: PermissionQuery,
) -> Result<PermissionReview, Refusal> {
    let store = airk_core::agent_assist::settings::Store::new(
        context.root.as_ref().unwrap().join("fixture.settings"),
    );
    super::super::permissions::resolve(&store.document(""), query.agent, query.draft)
}

#[test]
fn prepared_full_without_acknowledgement_refuses_browser_editor_and_console_before_adapter_launch()
{
    use airk_core::agent_assist::settings::{Store, workbench_permissions::PermissionChange};
    for (kind, wire, selection) in [
        (OwnerKind::BrowserPage, "browser_page", "admin"),
        (OwnerKind::VscodePanel, "vscode_panel", "window"),
        (OwnerKind::TerminalConsole, "terminal_console", "window"),
    ] {
        for (saved, revoke, resume) in [
            (None, false, false),
            (Some(PermissionLevel::FullAccess), false, false),
            (Some(PermissionLevel::AskBeforeEditing), false, false),
            (None, true, false),
            (None, true, true),
        ] {
            let root = tempfile::tempdir().unwrap();
            let store = Store::new(root.path().join("fixture.settings"));
            let write = |change| {
                store
                    .apply_permission(&PermissionUpdate {
                        agent: AgentCli::Claude,
                        expected_revision: store.document("").revision,
                        change,
                        action_token: None,
                    })
                    .unwrap()
            };
            if let Some(level) = saved {
                write(PermissionChange::Save { level });
            }
            if revoke {
                write(PermissionChange::AcknowledgeFullAccess);
            }
            let channel = if kind == OwnerKind::BrowserPage {
                OwnerChannel::BrowserHelper
            } else {
                OwnerChannel::Fixture(kind)
            };
            let mut host = Host::with_channel(channel, &pending_packet_owner).unwrap();
            host.help_root = Some(root.path().into());
            host.permission_reader = isolated_permission;
            host.preview_adapter = PreviewAdapter {
                binding: |input| {
                    Ok(WorkbenchAdmissionBinding {
                        effective_edit_mode: input.edit_mode,
                        history: input.history.clone(),
                        ..fixture_preview_binding(input)?
                    })
                },
                launch: |_| panic!("unacknowledged Full access reached the vendor launcher"),
            };
            hello(&mut host, wire);
            let mut draft = composed_draft(root.path());
            let body = &mut draft["prepare_turn"];
            body["captured_scope"]["selection"]["owner"] = json!(selection);
            body["preview_binding"]["scope"] = body["captured_scope"].clone();
            body["edit_mode"] = json!("full_access");
            body["permission_revision"] = json!(store.document("").revision);
            if resume {
                body["history"] = json!({"kind":"resume","vendor_session_id":"fixture-session"});
            }
            let history = body["history"].clone();
            let scope = body["captured_scope"].clone();
            let preview = request(&mut host, 9, draft).unwrap();
            assert_eq!(preview["status"], "turn_prepared", "{wire} {preview}");
            let claim = prepared_claim(&preview, &scope);
            assert_eq!(
                request(&mut host, 10, claim).unwrap()["status"],
                "workbench_admission_held"
            );
            if revoke {
                write(PermissionChange::RevokeFullAccess);
            }
            let mut send = start_body(2);
            send["send"]["edit_mode"] = json!("full_access");
            send["send"]["history"] = history;
            send["send"]["packet"] = preview["result"]["outcome"]["request"].clone();
            let refused = request(&mut host, 11, send).unwrap();
            assert_eq!(
                refused["code"],
                super::super::permissions::ACK_REQUIRED,
                "{wire} {refused}"
            );
            assert!(host.turns.is_empty());
        }
    }
}

#[test]
fn browser_acknowledgement_review_cannot_replay_after_revoke_noop_or_helper_replacement() {
    use airk_core::agent_assist::settings::Store;
    let root = tempfile::tempdir().unwrap();
    let helper = || {
        let mut host =
            Host::with_channel(OwnerChannel::BrowserHelper, &pending_packet_owner).unwrap();
        host.help_root = Some(root.path().into());
        host.permission_reader = isolated_permission;
        host.permission_writer = |path, _, update| {
            let document = Store::new(path.join("fixture.settings"))
                .apply_permission(&update)
                .map_err(|_| "settings_revision_changed")?;
            super::super::permissions::resolve(&document, update.agent, None)
        };
        hello(&mut host, "browser_page");
        host
    };
    let mut host = helper();
    let ask = json!({"review_permission":{"agent":"claude"}});
    let mutation = |r: &Value, action: &str| {
        json!({"update_permission":{
            "agent":"claude","action_token":r["action_token"],"expected_revision":r["policy"]["settings_revision"],"change":{"action":action}
        }})
    };
    let initial = request(&mut host, 31, ask.clone()).unwrap()["review"].clone();
    let old_ack = mutation(&initial, "acknowledge_full_access");
    let mut other = helper();
    let foreign = request(&mut other, 32, ask.clone()).unwrap()["review"].clone();
    assert_ne!(initial["action_token"], foreign["action_token"]);
    assert_eq!(
        request(&mut other, 33, old_ack.clone()).unwrap()["code"],
        "workbench_permission_review_expired"
    );
    let acknowledged = request(&mut host, 34, old_ack.clone()).unwrap()["review"].clone();
    assert_eq!(acknowledged["policy"]["full_access_acknowledged"], true);
    let revoked =
        request(&mut host, 35, mutation(&acknowledged, "revoke_full_access")).unwrap()["review"]
            .clone();
    assert_eq!(revoked["policy"]["full_access_acknowledged"], false);
    assert_ne!(
        revoked["policy"]["settings_revision"],
        initial["policy"]["settings_revision"]
    );
    assert_eq!(
        request(&mut host, 36, old_ack).unwrap()["code"],
        "workbench_permission_review_expired"
    );
    assert_eq!(
        request(
            &mut other,
            37,
            mutation(&foreign, "acknowledge_full_access")
        )
        .unwrap()["code"],
        "settings_revision_changed"
    );
    let noop = mutation(&revoked, "revoke_full_access");
    let after = request(&mut host, 38, noop.clone()).unwrap()["review"].clone();
    assert_ne!(
        revoked["policy"]["settings_revision"],
        after["policy"]["settings_revision"]
    );
    assert_eq!(
        request(&mut host, 39, noop).unwrap()["code"],
        "workbench_permission_review_expired"
    );
    assert_eq!(
        request(&mut host, 40, ask).unwrap()["review"]["policy"]["full_access_acknowledged"],
        false
    );
}

#[test]
fn skill_refusals_preserve_cli_and_owner_payloads_for_stale_unmanaged_and_linked_files() {
    use crate::agents::skills::{self, Profiles};
    use clap::Parser;
    #[derive(Parser)]
    struct Args {
        #[command(flatten)]
        command: skills::Command,
    }
    for (case, code) in [
        ("stale", "workbench_skill_revision_changed"),
        ("unmanaged", "workbench_skill_unmanaged"),
        ("linked", "workbench_skill_unsafe_target"),
    ] {
        let fixture = tempfile::tempdir().unwrap();
        let state = fixture.path().join("state");
        let home = fixture.path().join("home");
        for dir in [&home, &state] {
            airk_ipc::endpoint::create_root(dir).unwrap();
        }
        let profiles = Profiles::isolated(home.clone());
        let id = "airk-workbench-search";
        let folder = home.join(".gemini/skills").join(id);
        let stub = folder.join("SKILL.md");
        if case == "unmanaged" {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&stub, "third-party skill").unwrap();
        }
        let inventory = skills::inventory(
            &profiles,
            &state,
            AgentCli::Gemini,
            crate::workbench::skill_executable,
        )
        .unwrap();
        let row = inventory.skills.iter().find(|r| r.skill == id).unwrap();
        if case == "linked" {
            let cmd = Args::try_parse_from([
                "skills",
                "install",
                "--agent",
                "gemini",
                "--skill",
                id,
                "--expected-revision",
                &row.revision,
            ])
            .unwrap();
            cmd.command
                .run_in(&profiles, &state, crate::workbench::skill_executable)
                .unwrap();
            std::fs::hard_link(&stub, home.join("user-copy")).unwrap();
        }
        let reviewed = skills::inventory(
            &profiles,
            &state,
            AgentCli::Gemini,
            crate::workbench::skill_executable,
        )
        .unwrap();
        let row = reviewed.skills.iter().find(|r| r.skill == id).unwrap();
        let revision = if case == "stale" {
            "obsolete"
        } else {
            &row.revision
        };
        let action = if case == "linked" {
            "remove"
        } else {
            "install"
        };
        let native = Args::try_parse_from([
            "skills",
            action,
            "--agent",
            "gemini",
            "--skill",
            id,
            "--expected-revision",
            revision,
        ])
        .unwrap()
        .command
        .run_in(&profiles, &state, crate::workbench::skill_executable)
        .unwrap_err();
        let error = skills::failure(native);
        assert_eq!(error.code, code, "{case}: {error:?}");
        let cli_error = skills::error_line(error);
        for (kind, label) in [
            (OwnerKind::BrowserPage, "browser_page"),
            (OwnerKind::VscodePanel, "vscode_panel"),
            (OwnerKind::TerminalConsole, "terminal_console"),
        ] {
            let channel = if kind == OwnerKind::BrowserPage {
                OwnerChannel::BrowserHelper
            } else {
                OwnerChannel::Fixture(kind)
            };
            let mut host = Host::with_channel(channel, &pending_packet_owner).unwrap();
            host.help_root = Some(state.clone());
            host.isolated_profiles = Some(profiles.clone());
            hello(&mut host, label);
            let review =
                request(&mut host, 31, json!({"review_skills":{"agent":"gemini"}})).unwrap();
            assert_eq!(review["status"], "skills_reviewed");
            let result=request(&mut host,32,json!({"change_skill":{"agent":"gemini","skill":id,"expected_revision":revision,"action":action}})).unwrap();
            assert_eq!(result["status"], "skill_refused");
            assert_eq!(Some(result["skill_error"].clone()), cli_error.native);
        }
    }
}

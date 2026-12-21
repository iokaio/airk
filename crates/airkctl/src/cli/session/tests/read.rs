// SPDX-License-Identifier: Apache-2.0
//! The relayed evidence reads: what a window may send, what this process adds,
//! and how a cancelled, closed or cut-off read ends.
use super::*;
use crate::cli::reads::tests::native::{
    code_read, delivered, found, hit, one_folder, overview, refused, tree_status,
};

/// The native pipe with one scripted answer for a read. Everything else is
/// refused, so a test also proves that nothing else reached it.
struct ReadService {
    instance: Mutex<Incarnation>,
    /// Closed, it holds an answer back.
    answers: Gate,
    calls: Mutex<Vec<Value>>,
    answer: Mutex<Option<Result<ControlResponse, ErrorLine>>>,
    /// Told when a read began, and when it ended by cancellation.
    began: Sender<()>,
    ended: Sender<()>,
}

impl ReadService {
    fn new(
        answer: Option<Result<ControlResponse, ErrorLine>>,
    ) -> (Arc<Self>, Receiver<()>, Receiver<()>) {
        let (began, starts) = channel();
        let (ended, ends) = channel();
        let service = Self {
            instance: Mutex::new(E1.parse().unwrap()),
            answers: Gate::default(),
            calls: Mutex::default(),
            answer: Mutex::new(answer),
            began,
            ended,
        };
        (Arc::new(service), starts, ends)
    }

    fn calls(&self) -> Vec<Value> {
        self.calls.lock().unwrap().clone()
    }
}

impl Service for ReadService {
    fn instance(&self) -> Result<Incarnation, ErrorLine> {
        Ok(*self.instance.lock().unwrap())
    }

    fn request_until(
        &self,
        method: ControlMethod,
        _expected: Incarnation,
        _deadline: Option<std::time::Instant>,
    ) -> Result<ControlResponse, ErrorLine> {
        assert!(
            matches!(method, ControlMethod::WindowOpen { .. }),
            "an ordinary call reached the pipe"
        );
        Ok(ControlResponse::Failure {
            code: "fixture_has_no_window".into(),
        })
    }

    fn read(
        &self,
        method: ControlMethod,
        expected: Incarnation,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<ControlResponse>, ErrorLine> {
        assert_eq!(expected.to_string(), E1);
        let sent = serde_json::to_value(&method).unwrap();
        self.calls.lock().unwrap().push(sent);
        // A test that awaits nothing here has dropped its receiver.
        let _ = self.began.send(());
        let answer = self.answer.lock().unwrap().take();
        if let Some(answer) = answer {
            self.answers.pass();
            return answer.map(Some);
        }
        while !cancelled() {
            std::thread::yield_now();
        }
        let _ = self.ended.send(());
        Ok(None)
    }
}

fn started(service: &Arc<ReadService>) -> Client {
    started_at(service, &Arc::new(ManualClock::default()))
}

fn started_at(service: &Arc<ReadService>, clock: &Arc<ManualClock>) -> Client {
    let mut options = options(clock, None, unused);
    let connected = service.clone();
    options.connect = Some(Arc::new(
        move || Some(connected.clone() as Arc<dyn Service>),
    ));
    let mut client = Client::start(options);
    assert_eq!(client.ask(&hello())["outcome"]["status"], "hello");
    client
}

fn search() -> Value {
    json!({
        "base": {"kind": "named", "name": "group:Payments"},
        "operation": {"op": "search", "input": {"query": "settlement date"}}
    })
}

fn document() -> Value {
    json!({
        "base": {"kind": "named", "name": "folder:Payments"},
        "operation": {"op": "read", "input": {"path": "src/csv.rs", "lines": {"start": 9, "end": 10}}}
    })
}

fn profile() -> Value {
    json!({
        "base": {"kind": "named", "name": "folder:Payments"},
        "operation": {"op": "overview", "input": {}}
    })
}

fn evidence(byte: u8, request: Value) -> Value {
    frame(
        byte,
        json!({"control": {"method": {"evidence_read": {"request": request}}}}),
    )
}

fn tree(byte: u8, request: Value) -> Value {
    frame(
        byte,
        json!({"control": {"method": {"location_tree": {"request": request}}}}),
    )
}

fn typed(reply: Value) -> Option<Result<ControlResponse, ErrorLine>> {
    Some(Ok(serde_json::from_value(reply).unwrap()))
}

fn control(byte: u8, response: &Value) -> Value {
    json!({"id": id(byte), "outcome": {"status": "control", "response": response}})
}

fn tree_reply() -> Value {
    json!({"status": "location_tree", "reply": {"status": tree_status(), "rows": [],
        "total": {"kind": "exact", "count": 0}}})
}

/// A complete attempt, as the native request type spells it.
fn attempt(byte: u8, remaining_ns: u64) -> Value {
    let clock = if cfg!(windows) {
        "windows_performance_counter"
    } else {
        "unix_monotonic"
    };
    json!({"schema": 1, "request_id": id(byte), "clock": clock,
        "expires_monotonic_ns": remaining_ns, "remaining_ns": remaining_ns})
}

fn answered() -> Option<Result<ControlResponse, ErrorLine>> {
    Some(Ok(ControlResponse::Failure {
        code: "fixture_answer".into(),
    }))
}

#[test]
fn a_relayed_search_names_its_base_and_gets_the_client_and_the_attempt_here() {
    let (service, _, _) = ReadService::new(answered());
    let mut client = started(&service);
    let reply = client.ask(&evidence(2, search()));
    assert_eq!(
        reply,
        json!({"id": id(2), "outcome": {"status": "control",
            "response": {"status": "failure", "code": "fixture_answer"}}})
    );
    let calls = service.calls();
    assert_eq!(calls.len(), 1);
    let sent = &calls[0]["evidence_read"]["request"];
    assert_eq!(
        sent["base"],
        json!({"kind": "named", "name": "group:Payments"})
    );
    assert_eq!(sent["operation"]["op"], "search");
    assert_eq!(sent["operation"]["input"]["query"], "settlement date");
    assert_eq!(sent["usage_client"], "vscode");
    // The search allowance: 120 seconds of work and 5 of delivery.
    assert_eq!(sent["read_attempt"], attempt(2, 125_000_000_000));
    assert_eq!(client.eof().1, 0);
}

#[test]
fn a_relayed_location_tree_gets_an_attempt_and_no_client() {
    let (service, _, _) = ReadService::new(answered());
    let mut client = started(&service);
    client.ask(&tree(
        2,
        json!({"base": {"kind": "workspace", "path": "C:/work/payments"}}),
    ));
    let sent = &service.calls()[0]["location_tree"]["request"];
    assert_eq!(
        sent["base"],
        json!({"kind": "workspace", "path": "C:/work/payments"})
    );
    assert_eq!(sent["read_attempt"], attempt(2, 125_000_000_000));
    assert!(sent.get("usage_client").is_none());
    assert_eq!(client.eof().1, 0);
}

#[test]
fn a_window_cannot_supply_a_client_an_attempt_an_audience_or_a_grant() {
    let (service, _, _) = ReadService::new(None);
    let mut client = started(&service);
    let with = |member: &str, value: Value| {
        let mut request = search();
        request[member] = value;
        request
    };
    let mut complete = with("usage_client", json!("cli"));
    complete["read_attempt"] = attempt(9, 1);
    let mut bodies = vec![
        // The complete native request decodes, and is refused all the same.
        complete,
        with("usage_client", json!("cli")),
        with("usage_client", json!("vscode")),
        with("read_attempt", attempt(9, 1)),
        with("read_attempt", Value::Null),
        with("audience", json!("owner")),
        with("lease", json!("1a".repeat(32))),
        with("selection", json!({"open": {}})),
    ];
    let mut nameless = search();
    nameless.as_object_mut().unwrap().remove("base");
    bodies.push(nameless);
    for (index, body) in bodies.into_iter().enumerate() {
        let byte = 0x20 + index as u8;
        assert_eq!(
            client.ask(&evidence(byte, body.clone())),
            failure(byte, "session_invalid_request", false),
            "{body}"
        );
    }
    let timed = json!({"base": {"kind": "named", "name": "payments"},
        "read_attempt": attempt(9, 1)});
    assert_eq!(
        client.ask(&tree(0x40, timed)),
        failure(0x40, "session_invalid_request", false)
    );
    // A method outside the reviewed set is still refused before the pipe.
    assert_eq!(
        client.ask(&frame(
            0x41,
            json!({"control": {"method": "lifecycle_status"}})
        )),
        failure(0x41, "session_command_refused", false)
    );
    assert_eq!(client.eof().1, 0);
    assert!(service.calls().is_empty());
}

#[test]
fn a_read_before_hello_is_refused() {
    let (service, _, _) = ReadService::new(None);
    let clock = Arc::new(ManualClock::default());
    let mut client = Client::start(options(&clock, None, unused));
    assert_eq!(
        client.ask(&evidence(2, search())),
        failure(2, "session_invalid_request", false)
    );
    assert_eq!(client.eof().1, 0);
    assert!(service.calls().is_empty());
}

#[test]
fn cancelling_a_relayed_read_ends_it() {
    let (service, began, ended) = ReadService::new(None);
    let mut client = started(&service);
    client.send(&evidence(2, search()));
    began.recv_timeout(OBSERVE).unwrap();
    client.send(&frame(3, json!({"cancel": {"target": id(2)}})));
    ended
        .recv_timeout(OBSERVE)
        .expect("the read did not end with its request");
    let mut replies = [client.next(), client.next()];
    replies.sort_by_key(|reply| reply["id"].to_string());
    for (reply, byte) in replies.iter().zip([2, 3]) {
        assert_eq!(
            *reply,
            json!({"id": id(byte), "outcome": {"status": "cancelled"}})
        );
    }
    assert_eq!(client.eof().1, 0);
}

#[test]
fn closing_the_session_ends_its_relayed_read() {
    let (service, began, ended) = ReadService::new(None);
    let mut client = started(&service);
    client.send(&evidence(2, search()));
    began.recv_timeout(OBSERVE).unwrap();
    client.input = None;
    ended
        .recv_timeout(OBSERVE)
        .expect("the read outlived its session");
}

#[test]
fn a_reply_the_service_cut_off_arrives_as_a_failure() {
    let (service, _, _) = ReadService::new(Some(Err(ErrorLine::new(
        ExitClass::ServiceMissing,
        "service_channel_disconnected",
        true,
        "The AIRK service connection closed before it answered.",
    ))));
    let mut client = started(&service);
    assert_eq!(
        client.ask(&evidence(2, search())),
        json!({"id": id(2), "outcome": {"status": "control",
            "response": {"status": "failure", "code": "service_channel_disconnected"}}})
    );
    assert_eq!(client.eof().1, 0);
}

/// The service answers a read with its own reply, a refusal or a retry. Any
/// other form is not relayed, because it can hold what no window may see.
#[test]
fn only_the_reply_of_that_read_reaches_the_window() {
    let retry = json!({"status": "retry", "code": "registry_busy", "retry_after_ms": 100});
    let found = found(one_folder("current"), Vec::new(), None);
    let failed = refused(json!({"code": "index_unavailable", "retryable": true,
        "message": "Not now."}));
    for (reply, relayed_by) in [
        (found, &["search"][..]),
        (delivered(code_read("matched")), &["read"]),
        (overview(&[("a.toml", "matched")]), &["overview"]),
        (failed, &["search", "read", "overview"]),
        (tree_reply(), &["tree"]),
        (retry, &["search", "read", "overview", "tree"]),
    ] {
        for kind in ["search", "read", "overview", "tree"] {
            let (service, _, _) = ReadService::new(typed(reply.clone()));
            let mut client = started(&service);
            let answer = client.ask(&match kind {
                "search" => evidence(2, search()),
                "read" => evidence(2, document()),
                "overview" => evidence(2, profile()),
                _ => tree(2, json!({"base": {"kind": "named", "name": "payments"}})),
            });
            let expected = if relayed_by.contains(&kind) {
                control(2, &reply)
            } else {
                control(
                    2,
                    &json!({"status": "failure", "code": "unexpected_response"}),
                )
            };
            assert_eq!(answer, expected, "{kind}");
            assert_eq!(client.eof().1, 0);
        }
    }
    // The reply to a window that opened holds its lease.
    let private = pipe("open_lease_held_by_session", &["window_open"], 1)[0]
        .1
        .clone();
    assert!(private.to_string().contains(&"1a".repeat(32)));
    let (service, _, _) = ReadService::new(typed(private));
    let mut client = started(&service);
    assert_eq!(
        client.ask(&evidence(2, search())),
        control(
            2,
            &json!({"status": "failure", "code": "unexpected_response"})
        )
    );
    let (_, code, text) = client.eof();
    assert_eq!(code, 0);
    assert!(!text.contains(&"1a".repeat(32)));
}

/// The window learns that the service restarted while a read is open on the old
/// one. The read is cancelled and answered then, long before its deadline,
/// although its worker would never return by itself.
#[test]
fn a_read_of_an_earlier_service_ends_with_a_restart_failure() {
    let (service, began, ended) = ReadService::new(None);
    let clock = Arc::new(ManualClock::default());
    let mut client = started_at(&service, &clock);
    client.send(&evidence(3, search()));
    began.recv_timeout(OBSERVE).unwrap();
    *service.instance.lock().unwrap() = E2.parse().unwrap();
    clock.advance(10_000);
    assert_eq!(
        client.next(),
        case(
            "responses",
            "service restart fails in-flight reads retryably"
        )
    );
    assert_eq!(
        client.next(),
        json!({"event": case("events", "service restart resync")["event"]})
    );
    ended.recv_timeout(OBSERVE).expect("the read was cancelled");
    let (rest, code, _) = client.eof();
    assert_eq!(code, 0);
    assert!(
        rest.iter().all(|frame| frame["id"] != id(3)),
        "one answer: {rest:?}"
    );
}

/// The window had cancelled the read before it learned of the restart. A late
/// reply of the old service is no answer either.
#[test]
fn a_cancelled_read_stays_cancelled_when_the_service_restarts() {
    let (service, began, _) =
        ReadService::new(typed(found(one_folder("current"), Vec::new(), None)));
    service.answers.set(true);
    let clock = Arc::new(ManualClock::default());
    let mut client = started_at(&service, &clock);
    client.send(&evidence(3, search()));
    began.recv_timeout(OBSERVE).unwrap();
    let answer = client.ask(&frame(4, json!({"cancel": {"target": id(3)}})));
    assert_eq!(answer["outcome"]["status"], "cancelled");
    *service.instance.lock().unwrap() = E2.parse().unwrap();
    clock.advance(10_000);
    assert_eq!(client.next()["event"]["reason"], "service_restarted");
    service.answers.set(false);
    let last = client.next();
    assert_eq!(
        (&last["id"], &last["outcome"]["status"]),
        (&json!(id(3)), &json!("cancelled"))
    );
    assert_eq!(client.eof().1, 0);
}

/// The service itself says that it is another one.
#[test]
fn a_read_that_finds_another_service_ends_with_a_restart_failure() {
    let changed = || "service_instance_changed";
    for answer in [
        Ok(ControlResponse::Failure {
            code: changed().into(),
        }),
        Err(ErrorLine::new(ExitClass::Refused, changed(), true, "x")),
    ] {
        let (service, _, _) = ReadService::new(Some(answer));
        let mut client = started(&service);
        assert_eq!(
            client.ask(&evidence(3, search())),
            case(
                "responses",
                "service restart fails in-flight reads retryably"
            )
        );
        assert_eq!(client.next()["event"]["reason"], "service_restarted");
        assert_eq!(client.eof().1, 0);
    }
}

/// A frame as a client writes its bytes, so that it can name a member twice.
fn raw_frame(body: &str) -> Vec<u8> {
    let mut bytes = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    bytes.extend_from_slice(body.as_bytes());
    bytes
}

#[test]
fn a_read_that_names_a_member_twice_is_malformed() {
    let (service, _, _) = ReadService::new(None);
    let mut client = started(&service);
    let base = r#""base": {"kind": "named", "name": "payments"}"#;
    let operation = r#""operation": {"op": "search", "input": {"query": "x"}}"#;
    let context = format!(
        r#""context": {}"#,
        crate::cli::reads::tests::native::context()
    );
    let bodies = [
        ("evidence_read", format!("{base}, {base}, {operation}")),
        (
            "evidence_read",
            format!("{base}, {operation}, {context}, {context}"),
        ),
        (
            "evidence_read",
            format!(
                r#""base": {{"kind": "named", "name": "payments", "name": "everything"}}, {operation}"#
            ),
        ),
        (
            "evidence_read",
            format!(
                r#"{base}, "operation": {{"op": "search", "input": {{"query": "x", "query": "y"}}}}"#
            ),
        ),
        ("location_tree", format!("{base}, {base}")),
        (
            "location_tree",
            format!(r#"{base}, "input": {{"depth": 1, "depth": 2}}"#),
        ),
        (
            "location_tree",
            format!(r#"{base}, "continuation": "a", "continuation": "b""#),
        ),
    ];
    for (index, (method, body)) in bodies.iter().enumerate() {
        let byte = 0x20 + index as u8;
        client.raw(raw_frame(&format!(
            r#"{{"id": "{}", "request": {{"control": {{"method": {{"{method}": {{"request": {{{body}}}}}}}}}}}}}"#,
            id(byte)
        )));
        assert_eq!(
            client.next(),
            failure(byte, "session_invalid_request", false),
            "{method}: {body}"
        );
    }
    assert_eq!(client.eof().1, 0);
    assert!(service.calls().is_empty());
}

/// An ID names one request in flight, whichever decoder took it.
#[cfg(windows)]
#[test]
fn a_read_cannot_take_the_id_of_a_workbench_request() {
    use crate::contract::workbench_owner::WorkbenchOwnerRequestFrame;
    use crate::workbench::broker::Broker;
    use airk_ipc::frame::{read_frame_limited, write_frame_limited};
    let (mut requests, input) = std::io::pipe().unwrap();
    let (output, mut replies) = std::io::pipe().unwrap();
    let broker = Broker::with_owner_streams(input, output).unwrap();
    let (seen, waiting) = channel();
    let (release, done) = channel::<()>();
    let host = std::thread::spawn(move || {
        let mut answer = |outcome: Value, before: &mut dyn FnMut()| {
            let frame: WorkbenchOwnerRequestFrame =
                read_frame_limited(&mut requests, MAX_REQUEST_FRAME_BYTES)
                    .unwrap()
                    .unwrap();
            before();
            write_frame_limited(
                &mut replies,
                &json!({"id": frame.id, "outcome": outcome}),
                MAX_RESPONSE_FRAME_BYTES,
            )
            .unwrap();
            replies.flush().unwrap();
        };
        answer(
            json!({"status": "hello", "protocol": 1, "owner_id": id(99), "lease_ms": 30000}),
            &mut || {},
        );
        answer(
            json!({"status": "refused", "code": "fixture_original_reply", "retryable": false}),
            &mut || {
                seen.send(()).unwrap();
                done.recv_timeout(OBSERVE).unwrap();
            },
        );
    });
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let mut options = options(
        &Arc::new(ManualClock::default()),
        Some(service.clone()),
        unused,
    );
    options.owner = Some(Box::new(|| false));
    let mut client = Client::start_with(options, |input, output, options| {
        serve_streams_with(input, output, options, broker)
    });
    client.ask(&hello());
    client.ask(&frame(
        2,
        json!({"hello": {"protocol": 1, "owner_kind": "vscode_panel"}}),
    ));
    client.send(&frame(3, json!({"feedback_form": {}})));
    waiting.recv_timeout(OBSERVE).unwrap();
    let base = json!({"base": {"kind": "named", "name": "payments"}});
    for read in [evidence(3, search()), tree(3, base)] {
        assert_eq!(
            client.ask(&read),
            failure(3, "session_invalid_request", false)
        );
    }
    release.send(()).unwrap();
    let original = client.next();
    assert_eq!(original["id"], id(3));
    assert_eq!(original["outcome"]["code"], "fixture_original_reply");
    assert_eq!(client.eof().1, 0);
    // The script holds the window's calls only, so neither read was sent.
    service.finished(&script);
    host.join().unwrap();
}

/// A native reply holds at most 4 MiB. A typed one near that size, with text
/// that JSON must escape, passes through the session unchanged.
#[test]
fn a_typed_reply_near_the_native_limit_passes_through_the_session() {
    const NATIVE_REPLY: usize = 4 * 1024 * 1024;
    let text = "\"settled\"\t\u{e4}\n".repeat(300);
    let row = |line: u32| {
        hit(
            &format!("src/file{line}.rs"),
            line,
            line + 1,
            &text,
            "matched",
        )
    };
    let size = |rows: &[Value]| {
        serde_json::to_vec(&found(one_folder("current"), rows.to_vec(), None))
            .unwrap()
            .len()
    };
    let count = (NATIVE_REPLY - size(&[])) / (size(&[row(1000)]) - size(&[]) + 1);
    let rows: Vec<Value> = (1000..1000 + u32::try_from(count).unwrap())
        .map(row)
        .collect();
    let reply = found(one_folder("current"), rows, None);
    let response: ControlResponse = serde_json::from_value(reply.clone()).unwrap();
    let native = serde_json::to_vec(&response).unwrap().len();
    assert!((NATIVE_REPLY - 16 * 1024..=NATIVE_REPLY).contains(&native));

    let (service, _, _) = ReadService::new(Some(Ok(response)));
    let mut client = started(&service);
    let relayed = client.ask(&evidence(2, search()));
    assert!(
        relayed == control(2, &reply),
        "the relayed reply differs from the native one"
    );
    assert_eq!(client.eof().1, 0);
}

/// The largest native request is 128 KiB. The session frame holds 192 KiB.
#[test]
fn the_largest_native_request_fits_one_session_frame() {
    const NATIVE_REQUEST: usize = 128 * 1024;
    const ENVELOPE: usize = 4 * 1024;
    let mut request = search();
    request["usage_client"] = json!("vscode");
    request["read_attempt"] = attempt(2, 1);
    let method: ControlMethod =
        serde_json::from_value(json!({"evidence_read": {"request": request}})).unwrap();
    assert_eq!(method.request_frame_budget(), NATIVE_REQUEST);
    assert_eq!(method.response_frame_budget(), 4 * 1024 * 1024);
    const { assert!(NATIVE_REQUEST + ENVELOPE <= MAX_REQUEST_FRAME_BYTES) };
}

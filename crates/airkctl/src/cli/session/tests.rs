// SPDX-License-Identifier: Apache-2.0
//! Session protocol 2 against the reviewed frames
//! (`fixtures/wire/airkctl_session_frames.json`) and the session's pipe frames
//! in the window-plane transcripts (`fixtures/split/i1/window_plane.json`).
//! Time is a manual clock; tests wait only for observed frames or pipe calls
//! under a deadline, never for a fixed interval.
use super::*;
mod admin;
mod backpressure;
#[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
mod editor_recording;
use serde_json::json;
use std::sync::mpsc::{Receiver, Sender, channel};

const FRAMES: &str = include_str!("../../../../../fixtures/wire/airkctl_session_frames.json");
const TRANSPORT_BUDGET: &str =
    include_str!("../../../../../fixtures/split/i2/transport_budget.json");
const PLANE: &str = include_str!("../../../../../fixtures/split/i1/window_plane.json");
/// Observation deadline for a frame or pipe call; never a sleep.
const OBSERVE: Duration = Duration::from_secs(30);
const E1: &str = "e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1";
const E2: &str = "e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2";

fn id(byte: u8) -> String {
    format!("{byte:02x}").repeat(16)
}

fn frame(byte: u8, request: Value) -> Value {
    json!({"id": id(byte), "request": request})
}

/// A fixture case's `json`, by list and name.
fn case(list: &str, name: &str) -> Value {
    let fixture: Value = serde_json::from_str(FRAMES).unwrap();
    fixture[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("{list}: {name}"))["json"]
        .clone()
}

fn transcript(name: &str) -> Vec<Value> {
    let plane: Value = serde_json::from_str(PLANE).unwrap();
    let case = plane["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("window plane case {name}"));
    case["transcript"].as_array().unwrap().clone()
}

/// `{"$fill_bytes": N}` is a value whose compact JSON is exactly N bytes.
fn expand(value: &Value) -> Value {
    match value {
        Value::Object(map) => match map.get("$fill_bytes").and_then(Value::as_u64) {
            Some(bytes) => Value::String("x".repeat(bytes as usize - 2)),
            None => Value::Object(map.iter().map(|(k, v)| (k.clone(), expand(v))).collect()),
        },
        Value::Array(items) => Value::Array(items.iter().map(expand).collect()),
        other => other.clone(),
    }
}

/// The first `take` session-originated pipe requests of `name` naming one of
/// `methods`, each with the reply that follows it.
fn pipe(name: &str, methods: &[&str], take: usize) -> Vec<(Value, Value)> {
    let steps = transcript(name);
    let script: Vec<_> = steps
        .iter()
        .enumerate()
        .filter(|(_, step)| step["channel"] == "pipe" && step.get("send").is_some())
        .filter(|(_, step)| {
            methods
                .iter()
                .any(|m| step["send"]["method"].get(*m).is_some())
        })
        .take(take)
        .map(|(index, step)| (expand(&step["send"]), expand(&steps[index + 1]["reply"])))
        .collect();
    assert_eq!(script.len(), take, "{name}: selected pipe steps");
    script
}

/// The session frames `name` sends or answers, in order.
fn session_steps(name: &str, key: &str) -> Vec<Value> {
    transcript(name)
        .into_iter()
        .filter(|step| step["channel"] == "session" && step.get(key).is_some())
        .map(|step| step[key].clone())
        .collect()
}

#[derive(Default)]
struct ManualClock {
    now: AtomicU64,
    wake: Mutex<Option<Wake>>,
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
    fn real_wait(&self, _ms: u64) -> Option<Duration> {
        None
    }
    fn attach(&self, wake: Wake) {
        *self.wake.lock().unwrap() = Some(wake);
    }
}

impl ManualClock {
    fn advance(&self, ms: u64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
        if let Some(wake) = self.wake.lock().unwrap().as_ref() {
            wake();
        }
    }
}

/// A gate the test opens and closes; closed blocks the holder.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    fn set(&self, closed: bool) {
        *self.0.0.lock().unwrap() = closed;
        self.0.1.notify_all();
    }
    fn pass(&self) {
        let mut closed = self.0.0.lock().unwrap();
        while *closed {
            closed = self.0.1.wait(closed).unwrap();
        }
    }
}

struct Input {
    frames: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    at: usize,
    read_next: Sender<()>,
}

impl Read for Input {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.pending.len() {
            let _ = self.read_next.send(());
            match self.frames.recv() {
                Ok(bytes) => (self.pending, self.at) = (bytes, 0),
                Err(_) => return Ok(0),
            }
        }
        let count = buffer.len().min(self.pending.len() - self.at);
        buffer[..count].copy_from_slice(&self.pending[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

struct Output {
    bytes: Sender<Vec<u8>>,
    gate: Gate,
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.gate.pass();
        self.bytes
            .send(bytes.to_vec())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Client {
    input: Option<Sender<Vec<u8>>>,
    output: Receiver<Vec<u8>>,
    buffer: Vec<u8>,
    exit: Receiver<u8>,
    gate: Gate,
    text: String,
    read_next: Receiver<()>,
}

impl Client {
    fn start(options: Options) -> Self {
        Self::start_with(options, serve_streams)
    }

    fn start_with(
        options: Options,
        serve: impl FnOnce(Input, Output, Options) -> u8 + Send + 'static,
    ) -> Self {
        let (input, frames) = channel();
        let (bytes, output) = channel();
        let (code, exit) = channel();
        let (read_next, reads) = channel();
        let gate = Gate::default();
        let writer = Output {
            bytes,
            gate: gate.clone(),
        };
        std::thread::spawn(move || {
            let reader = Input {
                frames,
                pending: Vec::new(),
                at: 0,
                read_next,
            };
            let _ = code.send(serve(reader, writer, options));
        });
        Self {
            input: Some(input),
            output,
            buffer: Vec::new(),
            exit,
            gate,
            text: String::new(),
            read_next: reads,
        }
    }

    fn raw(&self, bytes: Vec<u8>) {
        self.input.as_ref().unwrap().send(bytes).unwrap();
    }

    fn send(&self, frame: &Value) {
        let mut bytes = Vec::new();
        airk_ipc::frame::write_frame_limited(&mut bytes, frame, MAX_RESPONSE_FRAME_BYTES).unwrap();
        self.raw(bytes);
    }

    /// The next frame, or `None` once the session closed its output.
    fn try_next(&mut self) -> Option<Value> {
        loop {
            if self.buffer.len() >= 4 {
                let length = u32::from_be_bytes(self.buffer[..4].try_into().unwrap()) as usize;
                if self.buffer.len() >= 4 + length {
                    let body: Vec<u8> = self.buffer.drain(..4 + length).skip(4).collect();
                    self.text.push_str(&String::from_utf8_lossy(&body));
                    return Some(serde_json::from_slice(&body).unwrap());
                }
            }
            match self.output.recv_timeout(OBSERVE) {
                Ok(chunk) => self.buffer.extend(chunk),
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(mpsc::RecvTimeoutError::Timeout) => panic!("no session frame observed"),
            }
        }
    }

    fn next(&mut self) -> Value {
        self.try_next().expect("session frame")
    }

    fn ask(&mut self, frame: &Value) -> Value {
        self.send(frame);
        self.next()
    }

    /// Close stdin; returns the remaining frames and the exit code.
    fn eof(mut self) -> (Vec<Value>, u8, String) {
        self.input = None;
        let mut rest = Vec::new();
        while let Some(frame) = self.try_next() {
            rest.push(frame);
        }
        let code = self.exit.recv_timeout(OBSERVE).expect("session exit");
        (rest, code, self.text)
    }
}

/// The pipe as the session sees it: scripted session requests, every call
/// recorded. `Events` answers an empty page and is not recorded (the
/// transcripts elide event cursors).
struct FakeService {
    instance: Mutex<Incarnation>,
    script: Mutex<VecDeque<Value>>,
    replies: Mutex<VecDeque<Value>>,
    calls: Mutex<Vec<Value>>,
    called: Condvar,
}

impl FakeService {
    fn new(instance: &str, script: Vec<(Value, Value)>) -> Arc<Self> {
        let (sends, replies) = script.into_iter().unzip();
        Arc::new(Self {
            instance: Mutex::new(instance.parse().unwrap()),
            script: Mutex::new(sends),
            replies: Mutex::new(replies),
            calls: Mutex::new(Vec::new()),
            called: Condvar::new(),
        })
    }

    fn wait_calls(&self, count: usize) {
        let calls = self.calls.lock().unwrap();
        let (calls, timeout) = self
            .called
            .wait_timeout_while(calls, OBSERVE, |calls| calls.len() < count)
            .unwrap();
        assert!(!timeout.timed_out(), "pipe calls observed: {calls:?}");
    }

    /// Every scripted request was sent, exactly and in order.
    fn finished(&self, expected: &[(Value, Value)]) {
        let calls = self.calls.lock().unwrap();
        let sends: Vec<_> = expected.iter().map(|(send, _)| send.clone()).collect();
        assert_eq!(*calls, sends);
    }
}

impl Service for FakeService {
    fn instance(&self) -> Result<Incarnation, ErrorLine> {
        Ok(*self.instance.lock().unwrap())
    }

    fn request_until(
        &self,
        method: ControlMethod,
        expected: Incarnation,
        _deadline: Option<std::time::Instant>,
    ) -> Result<ControlResponse, ErrorLine> {
        if let ControlMethod::Events { .. } = method {
            let namespace: Incarnation = "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c".parse().unwrap();
            let tail = EventCursor {
                namespace,
                project: None,
                after: 0,
                through: None,
            };
            let page = EventPage {
                namespace,
                oldest_sequence: None,
                snapshot_through: 0,
                retained_prefix_lost: false,
                events: Vec::new(),
                next: None,
                tail,
            };
            return Ok(ControlResponse::Events { page });
        }
        let sent = json!({"protocol": 1, "expected_instance": expected,
            "method": serde_json::to_value(&method).unwrap()});
        let scripted = self.script.lock().unwrap().pop_front();
        let reply = self.replies.lock().unwrap().pop_front();
        self.calls.lock().unwrap().push(sent.clone());
        self.called.notify_all();
        match (scripted, reply) {
            (Some(scripted), Some(reply)) if scripted == sent => {
                Ok(serde_json::from_value(reply).unwrap())
            }
            _ => Err(ErrorLine::new(
                ExitClass::Refused,
                "unscripted_pipe_request",
                false,
                "unscripted",
            )),
        }
    }
}

struct Script<F>(F);

impl<F: Fn(&[String], &mut crate::cli::Io) -> u8 + Send + Sync> Invoker for Script<F> {
    fn run(&self, arguments: Vec<OsString>, io: &mut crate::cli::Io) -> u8 {
        let arguments: Vec<String> = arguments
            .into_iter()
            .map(|argument| argument.into_string().unwrap())
            .collect();
        assert_eq!(arguments[0], "airk", "the program name comes first");
        (self.0)(&arguments[1..], io)
    }
}

fn options(
    clock: &Arc<ManualClock>,
    service: Option<Arc<FakeService>>,
    invoker: impl Fn(&[String], &mut crate::cli::Io) -> u8 + Send + Sync + 'static,
) -> Options {
    let mut options = Options::new(
        "1.9.0",
        "1111111111111111111111111111111111111111111111111111111111111111",
    );
    options.capabilities = vec!["session/2".into(), "tools/1".into()];
    options.label = "workspace A".into();
    options.owner_pid = 4242;
    options.timing = Timing {
        clock: clock.clone(),
        drain_ms: 5_000,
        owner_poll_ms: 250,
        renew_every_ms: 10_000,
        event_poll_ms: 1_000,
    };
    options.connect = Some(Arc::new(move || {
        service.clone().map(|service| service as Arc<dyn Service>)
    }));
    options.invoker = Some(Arc::new(Script(invoker)));
    options
}

fn unused(_: &[String], _: &mut crate::cli::Io) -> u8 {
    panic!("no command may run")
}

fn hello() -> Value {
    case("requests", "hello names the client and its I2 contracts")
}

fn failure(byte: u8, code: &str, retryable: bool) -> Value {
    json!({"id": id(byte), "outcome": {"status": "failed", "code": code, "retryable": retryable}})
}

#[test]
fn hello_comes_first_and_answers_without_an_installation() {
    let clock = Arc::new(ManualClock::default());
    let mut client = Client::start(options(&clock, None, unused));
    let early = case("requests", "invoke without stdin");
    assert_eq!(
        client.ask(&early),
        failure(3, "session_protocol_mismatch", false)
    );
    let old = case(
        "invalid_requests",
        "protocol 1 hello lacks the client and contracts",
    );
    assert_eq!(
        client.ask(&old),
        failure(1, "session_protocol_mismatch", false)
    );
    let answer = case("responses", "hello before any installation is found");
    assert_eq!(client.ask(&hello()), answer);
    assert_eq!(
        client.ask(&hello()),
        failure(1, "session_invalid_request", false)
    );
    let relay = case("requests", "control relay names no control directory");
    assert_eq!(
        client.ask(&relay),
        case("responses", "control failure relay")
    );
    let unsubscribe = case("requests", "unsubscribe");
    assert_eq!(client.ask(&unsubscribe), case("responses", "unsubscribed"));
    let (rest, code, _) = client.eof();
    assert!(rest.is_empty());
    assert_eq!(code, 0);
}

#[test]
fn invalid_frames_are_refused_and_a_frame_without_an_id_closes() {
    let clock = Arc::new(ManualClock::default());
    let mut client = Client::start(options(&clock, None, unused));
    client.ask(&hello());
    let invalid: Vec<Value> = serde_json::from_str::<Value>(FRAMES).unwrap()["invalid_requests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| {
            !matches!(
                case["name"].as_str(),
                Some("protocol 1 hello lacks the client and contracts" | "non-canonical id")
            )
        })
        .map(|case| case["json"].clone())
        .collect();
    assert_eq!(invalid.len(), 9, "selected invalid requests");
    for frame in &invalid {
        let byte = u8::from_str_radix(&frame["id"].as_str().unwrap()[..2], 16).unwrap();
        assert_eq!(
            client.ask(frame),
            failure(byte, "session_invalid_request", false)
        );
    }
    client.send(&case("invalid_requests", "non-canonical id"));
    let (rest, code, _) = client.eof();
    assert!(rest.is_empty(), "nothing is answered after a codec failure");
    assert_eq!(code, 0);
}

#[test]
fn an_oversize_request_frame_closes_the_session() {
    let clock = Arc::new(ManualClock::default());
    let mut client = Client::start(options(&clock, None, unused));
    client.ask(&hello());
    client.raw(
        ((MAX_REQUEST_FRAME_BYTES + 1) as u32)
            .to_be_bytes()
            .to_vec(),
    );
    let (rest, code, _) = client.eof();
    assert!(rest.is_empty());
    assert_eq!(code, 0);
}

#[test]
fn scoring_names_are_refused_only_in_the_workbench_action_position() {
    let read = ["search", "scoring"].map(str::to_owned);
    let owner = ["--output", "json", "scoring", "status"].map(str::to_owned);
    assert!(!refused_command(&read));
    assert!(refused_command(&owner));
}
#[test]
fn settings_scoring_requires_native_owner_after_parsing() {
    for action in ["status", "on"] {
        let argv = ["airk", "--output", "json", "scoring", action]
            .map(OsString::from)
            .to_vec();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut io = crate::cli::Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut out,
            stderr: &mut err,
            full_responses: false,
            window: None,
        };
        let code = super::super::run_command_line(argv, &mut io, false);
        assert_eq!(code, ExitClass::Refused.code());
        assert!(out.is_empty());
        assert!(
            String::from_utf8(err)
                .unwrap()
                .contains("workbench_owner_unverified")
        );
    }
}

#[test]
fn one_shot_commands_and_budget_violations_are_refused_before_running() {
    let clock = Arc::new(ManualClock::default());
    let mut client = Client::start(options(&clock, None, unused));
    client.ask(&hello());
    let refused = case(
        "responses",
        "token-returning command is refused in a session",
    );
    for argv in [
        json!(["agents", "credential"]),
        json!(["--output", "json", "admin", "url"]),
        json!(["open"]),
        json!(["service", "uninstall"]),
        json!(["session"]),
        json!(["tools", "shell"]),
        json!(["scoring", "status"]),
        json!(["scoring", "remove"]),
        json!(["scoring", "on"]),
        json!(["scoring", "off"]),
        json!(["--service-runtime-dir", "C:\\x", "service", "rpc", "health"]),
    ] {
        let invoke = frame(9, json!({"invoke": {"argv": argv, "deadline_ms": 1000}}));
        assert_eq!(client.ask(&invoke), refused, "{argv}");
    }
    let too_many: Vec<String> = vec!["x".into(); MAX_INVOKE_ARGS + 1];
    let too_long = vec!["x".repeat(MAX_INVOKE_ARG_BYTES + 1)];
    for invoke in [
        json!({"argv": too_many, "deadline_ms": 1000}),
        json!({"argv": too_long, "deadline_ms": 1000}),
        json!({"argv": ["version"], "stdin": "x".repeat(MAX_INVOKE_STDIN_BYTES + 1), "deadline_ms": 1000}),
        json!({"argv": ["version"], "deadline_ms": 0}),
        json!({"argv": ["version"], "deadline_ms": MAX_INVOKE_DEADLINE_MS + 1}),
    ] {
        let reply = client.ask(&frame(9, json!({"invoke": invoke})));
        assert_eq!(reply, failure(9, "session_invalid_request", false));
    }
    assert_eq!(client.eof().1, 0);
}

#[test]
fn invoked_carries_the_three_channels_and_the_error_line() {
    let clock = Arc::new(ManualClock::default());
    let mut client = Client::start(options(&clock, None, |argv, io| {
        if argv[0] == "search" {
            io.stdout.write_all(b"{\"selected\":null}\n").unwrap();
            return 0;
        }
        let mut stdin = String::new();
        io.stdin.read_to_string(&mut stdin).unwrap();
        assert_eq!(stdin, "{\"draft\":1}");
        let line = ErrorLine::new(
            ExitClass::UnsupportedCapability,
            "not_yet_served",
            false,
            "This command is not served by this AIRK Service version.",
        );
        writeln!(io.stderr, "{}", serde_json::to_string(&line).unwrap()).unwrap();
        5
    }));
    client.ask(&hello());
    let search = case("requests", "invoke without stdin");
    assert_eq!(client.ask(&search), case("responses", "invoked success"));
    let prepare = case("requests", "invoke with stdin");
    assert_eq!(
        client.ask(&prepare),
        case(
            "responses",
            "invoked unsupported capability carries its error line"
        )
    );
    assert_eq!(client.eof().1, 0);
}

#[test]
fn real_command_invoker_carries_exact_agent_entries_through_the_session() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    // Exercise the actual retention writer in its qualified private Git/npm
    // fixture; a bare tempfile does not satisfy whole-file recovery policy.
    let project = crate::agents::config::EditableFixture::new();
    let root = crate::cli::plain(project.path().to_path_buf());
    let file = root.join(".mcp.json");
    let source = "{\"mcpServers\":{\"airk-remove\":{\"command\":\"airk\"},\"airk-keep\":{ \"command\" : \"airk\" }}}\n";
    std::fs::write(&file, source).unwrap();
    let clock = Arc::new(ManualClock::default());
    let mut actual = options(&clock, None, unused);
    actual.invoker = None; // Run the real parser and agents handler, not Script.
    let mut client = Client::start(actual);
    client.ask(&hello());
    let argv = |action: &str| {
        vec![
            "--output".to_string(),
            "json".into(),
            "agents".into(),
            action.into(),
            "--runtime-dir".into(),
            root.join("missing-control").to_string_lossy().into_owned(),
            "--project-folder".into(),
            root.to_string_lossy().into_owned(),
            "--no-user".into(),
        ]
    };
    let listed = client.ask(&frame(
        30,
        json!({"invoke": {"argv": argv("list"), "deadline_ms": 1000}}),
    ));
    assert_eq!(listed["outcome"]["exit_code"], 0, "{listed}");
    let report: Value =
        serde_json::from_str(listed["outcome"]["stdout"].as_str().unwrap()).unwrap();
    let entries = report["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    let selected = entries
        .iter()
        .find(|entry| entry["serverKey"] == "airk-remove")
        .unwrap();
    let mut remove = argv("remove");
    remove.extend(["--entry".into(), selected.to_string()]);
    let removed = client.ask(&frame(
        31,
        json!({"invoke": {"argv": remove, "deadline_ms": 1000}}),
    ));
    assert_eq!(removed["outcome"]["exit_code"], 0, "{removed}");
    let result: Value =
        serde_json::from_str(removed["outcome"]["stdout"].as_str().unwrap()).unwrap();
    assert_eq!(
        result,
        json!({
            "schema": 1,
            "actions": [{"file": file, "serverKey": "airk-remove", "connectionId": null, "changed": true, "error": null}],
            "blockers": [],
        }),
        "complete native removal outcome: {result}"
    );
    let after = std::fs::read_to_string(&file).unwrap();
    assert!(!after.contains("airk-remove"));
    assert!(after.contains("\"airk-keep\":{ \"command\" : \"airk\" }"));
    assert!(!root.join("missing-control").exists());
    assert_eq!(client.eof().1, 0);
}

#[test]
fn a_response_over_the_budget_is_refused_never_truncated() {
    let clock = Arc::new(ManualClock::default());
    let mut client = Client::start(options(&clock, None, |_, io| {
        let written = io
            .stdout
            .write_all(&vec![b'x'; MAX_RESPONSE_FRAME_BYTES + 1]);
        u8::from(written.is_err()) * 8
    }));
    client.ask(&hello());
    let invoke = frame(
        3,
        json!({"invoke": {"argv": ["search"], "deadline_ms": 1000}}),
    );
    assert_eq!(
        client.ask(&invoke),
        failure(3, "session_response_oversize", false)
    );
    assert_eq!(client.eof().1, 0);
}

#[test]
fn busy_cancel_and_deadline_answer_each_request_once() {
    let clock = Arc::new(ManualClock::default());
    let release = Gate::default();
    release.set(true);
    let held = release.clone();
    let mut client = Client::start(options(&clock, None, move |_, _| {
        held.pass();
        0
    }));
    client.ask(&hello());
    let running = [3, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17];
    for byte in running {
        client.send(&frame(
            byte,
            json!({"invoke": {"argv": ["search"], "deadline_ms": 60000}}),
        ));
    }
    let ninth = frame(
        5,
        json!({"invoke": {"argv": ["search"], "deadline_ms": 60000}}),
    );
    assert_eq!(client.ask(&ninth), case("responses", "busy is retryable"));
    let unknown = frame(0x20, json!({"cancel": {"target": id(0x30)}}));
    assert_eq!(
        client.ask(&unknown),
        failure(0x20, "session_invalid_request", false)
    );
    let cancel = frame(0x21, json!({"cancel": {"target": id(3)}}));
    assert_eq!(
        client.ask(&cancel),
        json!({"id": id(0x21), "outcome": {"status": "cancelled"}})
    );
    clock.advance(60_000);
    let mut answers: Vec<Value> = (0..running.len()).map(|_| client.next()).collect();
    answers.sort_by_key(|answer| answer["id"].as_str().unwrap().to_owned());
    assert_eq!(answers[0], case("responses", "cancelled"));
    for (answer, byte) in answers[1..].iter().zip(&running[1..]) {
        assert_eq!(*answer, failure(*byte, "session_deadline_exceeded", false));
    }
    release.set(false);
    let (rest, code, _) = client.eof();
    assert!(
        rest.is_empty(),
        "a finished command is never answered twice"
    );
    assert_eq!(code, 0);
}

fn close_a0() -> Vec<(Value, Value)> {
    pipe("grant_revoked_on_session_close", &["window_close"], 1)
}

#[test]
fn hello_opens_a_window_renews_it_and_closes_it_without_leaking_the_lease() {
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(pipe("renew_and_expiry", &["window_renew"], 1));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let mut options = options(&clock, Some(service.clone()), unused);
    options.capabilities = vec!["window-scope/1".into(), "assistance/1".into()];
    options.executable_sha256 = "3".repeat(64);
    let mut client = Client::start(options);
    let sends = session_steps("open_lease_held_by_session", "send");
    let replies = session_steps("open_lease_held_by_session", "reply");
    assert_eq!(client.ask(&sends[0]), replies[0]);
    clock.advance(9_999);
    clock.advance(1);
    service.wait_calls(2);
    let (rest, code, text) = client.eof();
    assert!(rest.is_empty());
    assert_eq!(code, 0);
    service.finished(&script);
    assert!(
        !text.contains(&"1a".repeat(32)),
        "the lease never reaches a session frame"
    );
}

#[test]
fn editor_session_renews_its_original_window_while_a_read_and_assistance_poll_are_held() {
    struct HeldCalls {
        service: Arc<FakeService>,
        ready: Sender<&'static str>,
        gate: Gate,
    }
    impl Service for HeldCalls {
        fn instance(&self) -> Result<Incarnation, ErrorLine> {
            self.service.instance()
        }
        fn request_until(
            &self,
            method: ControlMethod,
            expected: Incarnation,
            deadline: Option<std::time::Instant>,
        ) -> Result<ControlResponse, ErrorLine> {
            match method {
                ControlMethod::AssistanceDrain { .. } => {
                    self.ready.send("poll").unwrap();
                    self.gate.pass();
                    Ok(ControlResponse::AssistanceDrained {
                        drafts: vec![],
                        next: None,
                    })
                }
                ControlMethod::ToolsCall {
                    selection: airk_core::service::ToolSelection::Window { window_id, lease },
                    ..
                } => {
                    assert_eq!(expected.to_string(), E1);
                    assert_eq!(window_id.to_string(), id(0xa0));
                    assert_eq!(lease.as_str(), "1a".repeat(32));
                    self.ready.send("read").unwrap();
                    self.gate.pass();
                    Ok(ControlResponse::ToolResult { result: json!({}) })
                }
                other => self.service.request_until(other, expected, deadline),
            }
        }
    }
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(pipe(
        "scope_select_in_memory_grant",
        &["window_scope_grant"],
        1,
    ));
    script.extend(pipe("renew_and_expiry", &["window_renew"], 1));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let (ready, arrived) = channel();
    let gate = Gate::default();
    gate.set(true);
    let native = Arc::new(HeldCalls {
        service: service.clone(),
        ready,
        gate: gate.clone(),
    });
    let handler = native.clone();
    let mut opts = options(&clock, None, move |_, io| {
        let route = io
            .window
            .as_ref()
            .expect("session supplied its selected Window");
        let result = handler
            .request(
                ControlMethod::ToolsCall {
                    tool: "search".to_owned(),
                    arguments: Default::default(),
                    selection: airk_core::service::ToolSelection::Window {
                        window_id: route.window_id,
                        lease: route.lease.clone(),
                    },
                    response_mode: airk_core::service::ToolResponseMode::Full,
                    usage_client: airk_core::usage::ClientFamily::Vscode,
                    read_attempt: None,
                },
                route.instance,
            )
            .unwrap();
        assert!(matches!(result, ControlResponse::ToolResult { .. }));
        writeln!(io.stdout, "{{}}").unwrap();
        0
    });
    opts.connect = Some(Arc::new(move || Some(native.clone() as Arc<dyn Service>)));
    let mut client = Client::start(opts);
    client.ask(&hello());
    let select = session_steps("scope_select_in_memory_grant", "send");
    assert_eq!(client.ask(&select[0])["outcome"]["status"], "scope");
    assert_eq!(
        client.ask(&session_steps("drain_and_ack", "send")[0])["outcome"]["status"],
        "subscribed"
    );
    assert_eq!(arrived.recv_timeout(OBSERVE).unwrap(), "poll");
    client.send(&select[1]);
    assert_eq!(arrived.recv_timeout(OBSERVE).unwrap(), "read");
    clock.advance(10_000);
    service.wait_calls(3);
    gate.set(false);
    assert_eq!(client.next()["outcome"]["status"], "invoked");
    assert_eq!(client.eof().1, 0);
    service.finished(&script);
}

#[cfg(windows)]
#[test]
fn editor_renews_the_host_channel_and_window_while_a_workbench_request_is_pending() {
    use crate::contract::workbench_owner::WorkbenchOwnerRequestFrame;
    use crate::workbench::broker::Broker;
    use airk_ipc::frame::{read_frame_limited, write_frame_limited};
    let (mut requests, input) = std::io::pipe().unwrap();
    let (output, mut replies) = std::io::pipe().unwrap();
    let broker = Broker::with_owner_streams(input, output).unwrap();
    let (seen, waiting) = channel();
    let (release, done) = channel();
    let host = std::thread::spawn(move || {
        let mut next = || -> WorkbenchOwnerRequestFrame {
            read_frame_limited(&mut requests, MAX_REQUEST_FRAME_BYTES)
                .unwrap()
                .unwrap()
        };
        let mut reply = |id: Incarnation, outcome: Value| {
            write_frame_limited(
                &mut replies,
                &json!({"id":id,"outcome":outcome}),
                MAX_RESPONSE_FRAME_BYTES,
            )
            .unwrap();
            replies.flush().unwrap();
        };
        let hello = next();
        assert!(hello.request.get().contains("vscode_panel"));
        reply(
            hello.id,
            json!({"status":"hello","protocol":1,"owner_id":id(99),"lease_ms":30000}),
        );
        let slow = next();
        assert_eq!(
            serde_json::from_str::<Value>(slow.request.get()).unwrap(),
            json!({"capabilities":{}})
        );
        seen.send(()).unwrap();
        let renew = next();
        assert_eq!(
            serde_json::from_str::<Value>(renew.request.get()).unwrap(),
            json!({"renew_owner":{}})
        );
        reply(renew.id, json!({"status":"owner_renewed","lease_ms":30000}));
        done.recv_timeout(OBSERVE).unwrap();
        reply(
            slow.id,
            json!({"status":"refused","code":"fixture_original_reply","retryable":false}),
        );
    });
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(pipe("renew_and_expiry", &["window_renew"], 1));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let mut options = options(&clock, Some(service.clone()), unused);
    options.owner = Some(Box::new(|| false));
    let mut client = Client::start_with(options, |input, output, options| {
        serve_streams_with(input, output, options, broker)
    });
    client.ask(&hello());
    let hello = client.ask(&frame(
        2,
        json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}),
    ));
    assert_eq!(hello["outcome"]["status"], "hello");
    client.send(&frame(3, json!({"capabilities":{}})));
    waiting.recv_timeout(OBSERVE).unwrap();
    clock.advance(10_000);
    service.wait_calls(2);
    let renewal = client.ask(&frame(4, json!({"renew_owner":{}})));
    assert_eq!(renewal["id"], id(4));
    assert_eq!(
        renewal["outcome"],
        json!({"status":"owner_renewed","lease_ms":30000})
    );
    release.send(()).unwrap();
    let original = client.next();
    assert_eq!(original["id"], id(3));
    assert_eq!(original["outcome"]["code"], "fixture_original_reply");
    assert_eq!(client.eof().1, 0);
    service.finished(&script);
    host.join().unwrap();
}

#[test]
fn scope_grant_release_and_the_control_relay_follow_the_window_plane() {
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(pipe(
        "scope_select_in_memory_grant",
        &["window_scope_grant"],
        2,
    ));
    script.extend(pipe("scope_release", &["window_scope_release"], 2));
    script.extend(pipe(
        "relay_refuses_lease_methods",
        &["assistance_windows"],
        1,
    ));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let mut client = Client::start(options(&clock, Some(service.clone()), unused));
    client.ask(&hello());

    let select = session_steps("scope_select_in_memory_grant", "send");
    let granted = session_steps("scope_select_in_memory_grant", "reply");
    let reply = client.ask(&select[0]);
    for field in ["status", "scope_identity", "catalog_revision"] {
        assert_eq!(
            reply["outcome"][field], granted[0]["outcome"][field],
            "{field}"
        );
    }
    assert_eq!(reply["outcome"]["expires_at_ms"], 30001);
    let mut stale = select[0].clone();
    stale["id"] = json!(id(0x0a));
    stale["request"]["scope_select"]["selection"]["index_ids"] =
        json!(["idx_0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f"]);
    assert_eq!(
        client.ask(&stale),
        case("responses", "stale catalog revision refused by the service")
    );

    let release = session_steps("scope_release", "send");
    let released = session_steps("scope_release", "reply");
    assert_eq!(client.ask(&release[0]), released[0]);
    assert_eq!(
        client.ask(&release[0]),
        released[0],
        "release is idempotent"
    );

    let relay_sends = session_steps("relay_refuses_lease_methods", "send");
    let relay_replies = session_steps("relay_refuses_lease_methods", "reply");
    // Seven lease methods refused before the pipe, then W5 relayed.
    assert_eq!(relay_sends.len(), 8);
    assert_eq!(relay_replies.len(), relay_sends.len());
    for (send, reply) in relay_sends.iter().zip(&relay_replies) {
        assert_eq!(client.ask(send), *reply);
    }
    // §3.7: the relay refuses evidence brokerage before the pipe.
    let brokerage = frame(
        0x0c,
        json!({"control": {"method": {"connect": {
        "project": "c".repeat(64)}}}}),
    );
    assert_eq!(
        client.ask(&brokerage),
        json!({"id": id(0x0c), "outcome": {"status": "control", "response": {
            "status": "failure", "code": "console_brokerage_forbidden"}}})
    );
    // Decision 20 removed A1. The retired request is invalid before any pipe call.
    let launch_code = frame(
        0x0d,
        json!({"control": {"method": {"admin_launch_code": {}}}}),
    );
    assert_eq!(
        client.ask(&launch_code),
        failure(0x0d, "session_invalid_request", false)
    );
    let (_, code, text) = client.eof();
    assert_eq!(code, 0);
    service.finished(&script);
    assert!(!text.contains(&"1a".repeat(32)));
}

#[test]
fn assistance_drafts_are_delivered_once_and_acknowledged() {
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(pipe("drain_and_ack", &["assistance_drain"], 5));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let mut client = Client::start(options(&clock, Some(service.clone()), unused));
    client.ask(&hello());
    let sends = session_steps("drain_and_ack", "send");
    let events = session_steps("drain_and_ack", "event");
    let subscribed = client.ask(&sends[0]);
    assert_eq!(subscribed["outcome"]["status"], "subscribed");
    assert_eq!(subscribed["outcome"]["cursor"]["service_instance"], E1);
    assert_eq!(subscribed["outcome"]["cursor"]["window_id"], id(0xa0));
    let delivered = |client: &mut Client, expected: &[Value]| {
        for event in expected {
            let observed = client.next();
            assert_eq!(observed["event"]["kind"], "assistance_draft");
            assert_eq!(observed["event"]["draft"], event["draft"]);
            assert_eq!(observed["event"]["cursor"]["window_id"], id(0xa0));
        }
    };
    delivered(&mut client, &events[..8]);
    let acknowledged = session_steps("drain_and_ack", "reply");
    assert_eq!(client.ask(&sends[1]), acknowledged[1]);
    delivered(&mut client, &events[8..]);
    clock.advance(1_000);
    service.wait_calls(4);
    let ahead = frame(0x0d, json!({"assistance_ack": {"through": 12}}));
    assert_eq!(
        client.ask(&ahead),
        case("responses", "acknowledgement ahead of delivery refused")
    );
    let through = frame(0x0d, json!({"assistance_ack": {"through": 10}}));
    assert_eq!(
        client.ask(&through),
        case("responses", "drafts acknowledged")
    );
    let (rest, code, _) = client.eof();
    assert_eq!(
        rest,
        vec![case("events", "closing")],
        "repeats are suppressed"
    );
    assert_eq!(code, 0);
    service.finished(&script);
}

#[test]
fn an_overflowing_event_buffer_resyncs_once_and_redrains_from_the_acknowledgement() {
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    let drains = pipe("session_buffer_overflow_resync", &["assistance_drain"], 2);
    script.push(drains[0].clone());
    // The re-drain answers the same sequences; small bodies keep this step
    // from overflowing again while the test reads (sizes are pinned above).
    let (send, mut reply) = drains[1].clone();
    for draft in reply["drafts"].as_array_mut().unwrap() {
        draft["draft"] = json!("x");
    }
    script.push((send, reply));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let mut client = Client::start(options(&clock, Some(service.clone()), unused));
    client.ask(&hello());
    client.gate.set(true);
    client.send(&session_steps("session_buffer_overflow_resync", "send")[0]);
    service.wait_calls(2);
    // A maintenance pass starts only after the previous one was applied.
    clock.advance(1_000);
    service.wait_calls(3);
    client.gate.set(false);
    assert_eq!(client.next()["outcome"]["status"], "subscribed");
    assert_eq!(client.next(), case("events", "overflow resync"));
    for sequence in 1..=4 {
        let event = client.next();
        assert_eq!(event["event"]["kind"], "assistance_draft");
        assert_eq!(event["event"]["draft"]["sequence"], sequence);
    }
    let (rest, code, _) = client.eof();
    assert_eq!(rest, vec![case("events", "closing")]);
    assert_eq!(code, 0);
    service.finished(&script);
}

#[test]
fn handoffs_publish_through_the_window_and_foreign_cursors_are_refused() {
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(pipe("handoff_publish_and_read", &["handoff_publish"], 1));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let mut client = Client::start(options(&clock, Some(service.clone()), unused));
    client.ask(&hello());
    let sends = session_steps("handoff_publish_and_read", "send");
    let replies = session_steps("handoff_publish_and_read", "reply");
    assert_eq!(client.ask(&sends[0]), replies[0]);
    let foreign = case("requests", "subscribe resuming a scoped cursor");
    assert_eq!(
        client.ask(&foreign),
        case("responses", "cursor from another window is refused")
    );
    assert_eq!(client.eof().1, 0);
    service.finished(&script);
}

#[test]
fn a_service_restart_fails_the_read_resyncs_once_and_reopens_the_window() {
    let clock = Arc::new(ManualClock::default());
    let restart = "grant_revoked_on_service_restart";
    let mut script = pipe(restart, &["window_open", "window_scope_grant"], 2);
    script.extend(
        pipe(restart, &["window_renew", "window_open"], 3)
            .into_iter()
            .skip(1),
    );
    let lease = "2a".repeat(32);
    script.push((
        json!({"protocol": 1, "expected_instance": E2, "method": {"window_renew": {
            "window_id": id(0xa2), "lease": lease}}}),
        json!({"status": "window_renewed", "ttl_ms": 30000}),
    ));
    script.push((
        json!({"protocol": 1, "expected_instance": E2, "method": {"window_close": {
            "window_id": id(0xa2), "lease": lease}}}),
        json!({"status": "window_closed"}),
    ));
    let service = FakeService::new(E1, script.clone());
    let mut client = Client::start(options(&clock, Some(service.clone()), |_, io| {
        let line = ErrorLine::new(ExitClass::Refused, "service_instance_changed", true, "x");
        writeln!(io.stderr, "{}", serde_json::to_string(&line).unwrap()).unwrap();
        1
    }));
    client.ask(&hello());
    let select = session_steps("scope_select_in_memory_grant", "send");
    assert_eq!(client.ask(&select[0])["outcome"]["status"], "scope");
    *service.instance.lock().unwrap() = E2.parse().unwrap();
    let sends = session_steps(restart, "send");
    let replies = session_steps(restart, "reply");
    let events = session_steps(restart, "event");
    assert_eq!(client.ask(&sends[0]), replies[0]);
    assert_eq!(client.next(), json!({"event": events[0]}));
    service.wait_calls(4);
    clock.advance(10_000);
    service.wait_calls(5);
    let (rest, code, text) = client.eof();
    assert!(rest.is_empty(), "one resync per restart: {rest:?}");
    assert_eq!(code, 0);
    service.finished(&script);
    assert!(!text.contains(&lease) && !text.contains(&"1a".repeat(32)));
}

/// Selection authority S1b: with a W4 grant held, a read that names no
/// explicit selection reaches M3 under `selection: {"window": …}` fenced to
/// the session's instance (the TODO(3f.3) `Io` seam); without a grant it is
/// not routed.
#[test]
fn scope_select_in_memory_grant_reaches_the_read() {
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    script.extend(pipe(
        "scope_select_in_memory_grant",
        &["window_scope_grant"],
        1,
    ));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let read = transcript("scope_select_in_memory_grant")
        .into_iter()
        .find(|step| step["send"]["method"].get("tools_call").is_some())
        .expect("the fixture's M3 frame");
    let expected = (
        read["send"]["method"]["tools_call"]["selection"].clone(),
        read["send"]["expected_instance"].clone(),
    );
    let routed = Arc::new(Mutex::new(Vec::new()));
    let seen = routed.clone();
    let mut client = Client::start(options(&clock, Some(service.clone()), move |argv, io| {
        let route = io.window.as_deref().map(|route| {
            (
                json!({"window": {"window_id": route.window_id, "lease": route.lease}}),
                json!(route.instance),
            )
        });
        seen.lock().unwrap().push((argv.to_vec(), route));
        writeln!(io.stdout, "{{}}").unwrap();
        0
    }));
    client.ask(&hello());
    let before = frame(
        0x0b,
        json!({"invoke": {"argv": ["search", "--query", "fixture"], "deadline_ms": 60000}}),
    );
    assert_eq!(client.ask(&before)["outcome"]["status"], "invoked");
    let select = session_steps("scope_select_in_memory_grant", "send");
    assert_eq!(client.ask(&select[0])["outcome"]["status"], "scope");
    let invoked = client.ask(&select[1]);
    assert_eq!(invoked["outcome"]["exit_code"], 0, "{invoked}");
    let (rest, code, text) = client.eof();
    assert!(rest.is_empty());
    assert_eq!(code, 0);
    service.finished(&script);
    let argv: Vec<String> = ["search", "--query", "fixture"].map(String::from).to_vec();
    assert_eq!(
        *routed.lock().unwrap(),
        vec![(argv.clone(), None), (argv, Some(expected))]
    );
    assert!(
        !text.contains(&"1a".repeat(32)),
        "the lease stays in-process"
    );
}

/// The catalog moved from revision 12 to 13 in the same namespace.
fn catalog_detail_at(revision: u64) -> (Value, Value) {
    let method = ControlMethod::CatalogDetail {
        entity: airk_core::catalog_management::CatalogEntity::Index {
            id: "idx_01010101010101010101010101010101".parse().unwrap(),
        },
        expected_catalog_revision: None,
    };
    let reply = ControlResponse::CatalogDetail {
        detail: airk_core::catalog_management::CatalogDetail {
            namespace: "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a".parse().unwrap(),
            revision: CatalogRevision::try_from(revision).unwrap(),
            item: None,
        },
        capabilities: airk_core::index_catalog::CatalogCapabilities {
            maximum_registry_schema: 1,
            authority_contract: 1,
            policy_contract: 1,
            reference_refresh_contract: None,
            production_activation_enabled: true,
        },
    };
    (
        json!({"protocol": 1, "expected_instance": E1,
            "method": serde_json::to_value(&method).unwrap()}),
        serde_json::to_value(&reply).unwrap(),
    )
}

/// U99 Q4: a routed read refused with `scoped_read_unavailable` after a
/// catalog revision change re-selects once at the current revision and
/// retries once; the second refusal is returned unchanged. A later refusal
/// with no revision change re-selects nothing.
#[test]
fn a_stale_window_read_reselects_once_and_retries_once() {
    let clock = Arc::new(ManualClock::default());
    let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
    let granted = pipe("scope_select_in_memory_grant", &["window_scope_grant"], 1);
    let mut reselect = granted[0].clone();
    reselect.0["method"]["window_scope_grant"]["selection"]["expected_catalog_revision"] =
        json!(13);
    reselect.1 = json!({"status": "window_scope_granted", "scope_identity": "5d".repeat(32),
        "catalog_revision": 13, "expires_at_ms": 30002});
    script.extend(granted);
    script.push(catalog_detail_at(13));
    script.push(reselect);
    script.push(catalog_detail_at(13));
    script.extend(close_a0());
    let service = FakeService::new(E1, script.clone());
    let runs = Arc::new(AtomicU64::new(0));
    let counted = runs.clone();
    let budgets = Arc::new(Mutex::new(Vec::new()));
    let observed = budgets.clone();
    let elapsed = clock.clone();
    let mut client = Client::start(options(&clock, Some(service.clone()), move |_, io| {
        let invocation = counted.fetch_add(1, Ordering::SeqCst);
        observed
            .lock()
            .unwrap()
            .push(io.read_attempt.as_ref().unwrap().live_budget().unwrap());
        if invocation == 0 {
            elapsed.advance(250);
        }
        let route = io.window.as_deref_mut().expect("a routed read");
        route.refused = Some("scoped_read_unavailable".into());
        ExitClass::Refused.code()
    }));
    client.ask(&hello());
    let select = session_steps("scope_select_in_memory_grant", "send");
    assert_eq!(client.ask(&select[0])["outcome"]["status"], "scope");
    let first = client.ask(&select[1]);
    assert_eq!(
        first["outcome"]["exit_code"],
        ExitClass::Refused.code(),
        "{first}"
    );
    assert_eq!(runs.load(Ordering::SeqCst), 2, "the read and one retry");
    let observed = budgets.lock().unwrap();
    assert_eq!(observed.len(), 2);
    assert_eq!(observed[0].request_id, observed[1].request_id);
    assert_eq!(
        observed[0].expires_monotonic_ns,
        observed[1].expires_monotonic_ns
    );
    assert_eq!(
        observed[0].remaining_ns - observed[1].remaining_ns,
        250_000_000
    );
    drop(observed);
    let mut again = select[1].clone();
    again["id"] = json!(id(0x0d));
    let second = client.ask(&again);
    assert_eq!(
        second["outcome"]["exit_code"],
        ExitClass::Refused.code(),
        "{second}"
    );
    assert_eq!(
        runs.load(Ordering::SeqCst),
        3,
        "no re-select at the same revision"
    );
    let (rest, code, _) = client.eof();
    assert!(rest.is_empty());
    assert_eq!(code, 0);
    service.finished(&script);
}

/// A window-plane service that accepts every valid test grant, retaining the
/// authority actually installed by the session rather than only its UI effects.
struct ScopeRaceService {
    held: Mutex<Option<Value>>,
    grants: Mutex<Vec<Value>>,
    detail_pause: Option<(Sender<()>, Gate)>,
}

impl Service for ScopeRaceService {
    fn instance(&self) -> Result<Incarnation, ErrorLine> {
        Ok(E1.parse().unwrap())
    }

    fn request_until(
        &self,
        method: ControlMethod,
        expected: Incarnation,
        _deadline: Option<std::time::Instant>,
    ) -> Result<ControlResponse, ErrorLine> {
        assert_eq!(expected.to_string(), E1);
        let reply = match method {
            ControlMethod::WindowOpen { .. } => {
                pipe("open_lease_held_by_session", &["window_open"], 1)[0]
                    .1
                    .clone()
            }
            ControlMethod::WindowScopeGrant { selection, .. } => {
                let value = serde_json::to_value(&selection).unwrap();
                self.grants.lock().unwrap().push(value.clone());
                *self.held.lock().unwrap() = Some(value);
                json!({"status": "window_scope_granted", "scope_identity": "5c".repeat(32),
                    "catalog_revision": selection.expected_catalog_revision.get(), "expires_at_ms": 30001})
            }
            ControlMethod::WindowScopeRelease { .. } => {
                *self.held.lock().unwrap() = None;
                json!({"status": "window_scope_released"})
            }
            ControlMethod::CatalogDetail { .. } => {
                if let Some((entered, resume)) = &self.detail_pause {
                    entered.send(()).unwrap();
                    resume.pass();
                }
                catalog_detail_at(13).1
            }
            ControlMethod::WindowClose { .. } => close_a0()[0].1.clone(),
            _ => panic!("unexpected scope-race service operation"),
        };
        Ok(serde_json::from_value(reply).unwrap())
    }
}

fn stale_reselection_after_a_new_scope_choice(release: bool, during_detail: bool) {
    let clock = Arc::new(ManualClock::default());
    let resume = Gate::default();
    resume.set(true);
    let (entered, observed) = channel();
    let service = Arc::new(ScopeRaceService {
        held: Mutex::new(None),
        grants: Mutex::new(Vec::new()),
        detail_pause: during_detail.then(|| (entered.clone(), resume.clone())),
    });
    let runs = Arc::new(AtomicU64::new(0));
    let counted = runs.clone();
    let read_resume = resume.clone();
    let mut setup = options(&clock, None, move |_, io| {
        let first = counted.fetch_add(1, Ordering::SeqCst) == 0;
        if first && !during_detail {
            entered.send(()).unwrap();
            read_resume.pass();
        }
        io.window
            .as_deref_mut()
            .expect("the captured A route")
            .refused = Some("scoped_read_unavailable".into());
        ExitClass::Refused.code()
    });
    let connected = service.clone();
    setup.connect = Some(Arc::new(
        move || Some(connected.clone() as Arc<dyn Service>),
    ));
    let mut client = Client::start(setup);
    client.ask(&hello());
    let select = session_steps("scope_select_in_memory_grant", "send");
    assert_eq!(client.ask(&select[0])["outcome"]["status"], "scope");
    let a = select[0]["request"]["scope_select"]["selection"].clone();
    client.send(&select[1]);
    observed.recv_timeout(OBSERVE).expect("old A read paused");

    let mut expected_grants = vec![a];
    let expected_authority = if release {
        let request = frame(0x23, json!({"scope_release": {}}));
        assert_eq!(client.ask(&request)["outcome"]["status"], "scope_released");
        None
    } else {
        let mut b = select[0].clone();
        b["id"] = json!(id(0x22));
        b["request"]["scope_select"]["selection"]["index_ids"] =
            json!(["idx_02020202020202020202020202020202"]);
        assert_eq!(client.ask(&b)["outcome"]["status"], "scope");
        let authority = b["request"]["scope_select"]["selection"].clone();
        expected_grants.push(authority.clone());
        Some(authority)
    };
    assert_eq!(*service.held.lock().unwrap(), expected_authority);
    resume.set(false);
    let old = client.next();
    assert_eq!(old["id"], select[1]["id"]);
    assert_eq!(old["outcome"]["exit_code"], ExitClass::Refused.code());
    assert_eq!(
        *service.grants.lock().unwrap(),
        expected_grants,
        "an older read must not send another native A grant after B/release completed"
    );
    assert_eq!(*service.held.lock().unwrap(), expected_authority);
    assert_eq!(runs.load(Ordering::SeqCst), 1, "no stale read retry");
    let (rest, code, _) = client.eof();
    assert!(rest.is_empty());
    assert_eq!(code, 0);
}

#[test]
fn a_paused_read_cannot_restore_a_scope_replaced_by_b() {
    stale_reselection_after_a_new_scope_choice(false, false);
}

#[test]
fn a_paused_read_cannot_restore_a_released_scope() {
    stale_reselection_after_a_new_scope_choice(true, false);
}

#[test]
fn a_catalog_observation_cannot_restore_a_scope_replaced_by_b() {
    stale_reselection_after_a_new_scope_choice(false, true);
}

#[test]
fn a_catalog_observation_cannot_restore_a_released_scope() {
    stale_reselection_after_a_new_scope_choice(true, true);
}

/// U103 (contracts §3.8): the `control` relay forwards exactly the reviewed
/// operation-table rows that list `session`, plus W5; everything else is
/// refused before the pipe.
#[test]
fn the_control_relay_forwards_exactly_the_session_rows() {
    // Reviewed, checked-in expectation; not derived from the table reader.
    let expected: std::collections::BTreeSet<String> = [
        // U105: the Explorer's applied search scope sets an open
        // connection's defaults.
        "Cancel",
        "CatalogDetail",
        "CatalogPage",
        "CatalogPolicyStatus",
        "ConfigureWatch",
        "Enqueue",
        "Events",
        "ExplorerHandoff",
        "ExplorerOffline",
        "Health",
        "Inspection",
        "Job",
        "Logs",
        "NativeReadScoped",
        "Pause",
        "Progress",
        "Projects",
        "RecordClientError",
        "ResolveProject",
        "Retry",
        "ToolsCall",
        "ToolsCatalog",
        "UsageDocument",
        "Watch",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(*session_methods(), expected);
    let project = "c".repeat(64);
    let method = |value: Value| serde_json::from_value::<ControlMethod>(value).unwrap();
    for forwarded in [
        json!("health"),
        json!({"progress": {"project": project}}),
        json!({"watch": {"project": project}}),
        json!({"pause": {"project": project, "paused": true}}),
        json!({"configure_watch": {"project": project, "enabled": false}}),
        json!({"logs": {"limit": 5}}),
        json!({"assistance_windows": {}}),
    ] {
        assert!(
            matches!(relay_rule(&method(forwarded.clone())), Relay::Forward),
            "{forwarded}"
        );
    }
    for refused in [
        json!("shutdown"),
        json!("resources"),
        json!({"workers": {"projects": [project]}}),
        json!("lifecycle_status"),
    ] {
        assert!(
            matches!(relay_rule(&method(refused.clone())), Relay::Refuse),
            "{refused}"
        );
    }
    assert_eq!(
        method_name(&method(
            json!({"catalog_policy_status": {"index_id": format!("idx_{}", "a".repeat(32))}})
        )),
        Some("CatalogPolicyStatus".to_owned())
    );
    // The scoped native read row names the `NativeRead` variant.
    assert_eq!(table_spelling("NativeRead".to_owned()), "NativeReadScoped");
    assert_eq!(table_spelling("Progress".to_owned()), "Progress");
}

/// U105: an open read's index or set value named like a refused command word
/// is a value, not a command.
#[test]
fn open_read_selector_values_are_not_command_words() {
    let argv = |line: &[&str]| {
        line.iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };
    for value in ["--index", "--set"] {
        assert!(!refused_command(&argv(&[
            "tools", "call", "search", value, "shell"
        ])));
    }
    assert!(refused_command(&argv(&["tools", "shell"])));
}

/// Observe the real actor's literal boundary decisions, separately from historical frames.
#[test]
fn current_i2_transport_budget_cases_match_native_invoke_and_admin_admission() {
    let expected: Value = serde_json::from_str(TRANSPORT_BUDGET).unwrap();
    assert_eq!(expected["operation_deadline_ms"], 120_000);
    assert_eq!(expected["max_invoke_deadline_ms"], 125_000);
    let mut observed = expected.clone();
    let mut cases = Vec::new();
    for case in expected["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["json"]["request"].get("invoke").is_some())
    {
        let deadline = case["json"]["request"]["invoke"]["deadline_ms"]
            .as_u64()
            .unwrap();
        let clock = Arc::new(ManualClock::default());
        clock.advance(17);
        let in_command = clock.clone();
        let mut client = Client::start(options(&clock, None, move |argv, io| {
            assert_eq!(argv, ["version"]);
            let context = io
                .read_attempt
                .as_ref()
                .expect("one original Invoke parent");
            let first = context.live_budget().unwrap();
            assert_eq!(first.request_id.to_string(), id(10));
            assert_eq!(first.expires_monotonic_ns, (17 + deadline) * 1_000_000);
            assert_eq!(first.remaining_ns, deadline * 1_000_000);
            in_command.advance(5);
            let later = context.live_budget().unwrap();
            assert_eq!(later.expires_monotonic_ns, first.expires_monotonic_ns);
            assert_eq!(later.remaining_ns, (deadline - 5) * 1_000_000);
            assert_eq!(
                airk_core::read_attempt::READ_OPERATION_BUDGET.as_millis(),
                120_000
            );
            0
        }));
        client.ask(&hello());
        let reply = client.ask(&case["json"]);
        let accepted = reply["outcome"]["status"] == "invoked";
        assert_eq!(
            accepted,
            case["valid"].as_bool().unwrap(),
            "{}: {reply}",
            case["name"]
        );
        if !accepted {
            assert_eq!(reply, failure(10, "session_invalid_request", false));
        }
        assert_eq!(client.eof().1, 0);
        let mut row = case.clone();
        row["valid"] = json!(accepted);
        cases.push(row);
    }
    cases.extend(admin::observed_transport_budget_cases());
    observed["cases"] = json!(cases);
    assert_eq!(observed, expected);
    if let Some(output) = std::env::var_os("AIRK_I2_TRANSPORT_CASES_OUTPUT") {
        std::fs::write(
            output,
            serde_json::to_string_pretty(&observed).unwrap() + "\n",
        )
        .unwrap();
    }
}

#[cfg(windows)]
#[test]
fn feedback_bridge_keeps_stop_and_close_live_during_slow_gh() {
    use crate::{
        cli::feedback::tests::FakeGh,
        workbench::{
            broker::Broker, feedback_bridge_fixture, feedback_issue_pid, fixture_process_handle,
            native_handles, require_handles_signalled_until,
        },
    };
    use std::{os::windows::io::AsRawHandle, path::PathBuf};
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};

    struct ReleaseOnDrop(PathBuf);
    impl Drop for ReleaseOnDrop {
        fn drop(&mut self) {
            let _ = std::fs::write(&self.0, []);
        }
    }

    for action in ["stop", "close", "eof"] {
        let fake = FakeGh::new();
        let release = ReleaseOnDrop(fake.path().join("release-issue"));
        std::fs::write(fake.path().join("behavior"), "close-then-post").unwrap();
        let host = feedback_bridge_fixture(&fake);
        let host_handle = fixture_process_handle(host.id());
        let broker = Broker::with_feedback_fixture(host).unwrap();
        let clock = Arc::new(ManualClock::default());
        let mut script = pipe("open_lease_held_by_session", &["window_open"], 1);
        script.extend(close_a0());
        let service = FakeService::new(E1, script.clone());
        let mut options = options(&clock, Some(service.clone()), unused);
        options.owner = Some(Box::new(|| false));
        let mut client = Client::start_with(options, |input, output, options| {
            serve_streams_with(input, output, options, broker)
        });
        assert!(
            client.ask(&hello())["outcome"]["capabilities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|capability| capability == "workbench-owner-broker/1")
        );
        let owner = client.ask(&frame(
            2,
            json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}),
        ));
        assert_eq!(owner["outcome"]["status"], "hello");
        let form = client.ask(&frame(3, json!({"feedback_form":{}})));
        assert_eq!(form["outcome"]["status"], "feedback_form");
        let prepared = client.ask(&frame(
            4,
            json!({"feedback_prepare":{
                "kind":"feedback","title":"Public suggestion",
                "fields":["Workbench","Useful example","Café",""],"include_diagnostics":false
            }}),
        ));
        assert_eq!(prepared["outcome"]["status"], "feedback_prepared");
        let review = &prepared["outcome"]["review"];
        client.send(&frame(
            5,
            json!({"feedback_submit":{
                "review_id":review["review_id"],"duplicate_risk_digest":null
            }}),
        ));
        let issue = fixture_process_handle(feedback_issue_pid(fake.path()));
        let members = std::fs::read(fake.path().join("members.json")).unwrap();
        let jobs = native_handles(serde_json::from_slice(&members).unwrap());
        let custody: Value = serde_json::from_slice(
            &std::fs::read(fake.path().join(".airk-feedback-custody/dispatches.json")).unwrap(),
        )
        .unwrap();
        assert!(
            custody["dispatches"][review["review_sha256"].as_str().unwrap()].is_number(),
            "the reviewed digest must already be durable when gh receives delivery"
        );

        let drain = Instant::now() + Duration::from_secs(3);
        if action == "stop" {
            let reply = client.ask(&frame(
                6,
                json!({"stop":{"conversation_id":id(1),"click_id":id(2)}}),
            ));
            assert_eq!(reply["id"], id(6));
            assert_eq!(reply["outcome"]["status"], "turn");
            require_handles_signalled_until(&jobs, drain, 0);
            // A reply before the normal 4 s broker deadline would be a
            // refusal or timeout. Keep gh behind its explicit release gate.
            assert!(client.buffer.is_empty());
            assert!(matches!(
                client.output.recv_timeout(Duration::from_millis(4_200)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
        }

        if action == "eof" {
            let (frames, status, _) = client.eof();
            assert!(frames.is_empty());
            assert_eq!(status, 0);
            require_handles_signalled_until(&jobs, drain, 0);
        } else {
            let reply = client.ask(&frame(7, json!({"close_owner":{}})));
            assert_eq!(reply["id"], id(7));
            assert_eq!(reply["outcome"]["status"], "owner_closed");
            if action == "close" {
                require_handles_signalled_until(&jobs, drain, 0);
            }
            // The editor's I2 connection and W1 lease outlive the panel.
            assert_eq!(service.calls.lock().unwrap().len(), 1);
            std::fs::write(&release.0, []).unwrap();
            let posted = client.next();
            assert_eq!(posted["id"], id(5));
            assert_eq!(posted["outcome"]["result"]["status"], "posted");
            assert_eq!(client.eof().1, 0);
        }

        if action == "eof" {
            // SAFETY: both native process handles are owned for this assertion.
            assert_eq!(
                unsafe { WaitForSingleObject(issue.as_raw_handle(), 0) },
                WAIT_TIMEOUT
            );
            assert_eq!(
                unsafe { WaitForSingleObject(host_handle.as_raw_handle(), 0) },
                WAIT_TIMEOUT
            );
            std::fs::write(&release.0, []).unwrap();
        }
        require_handles_signalled_until(
            &[issue, host_handle],
            Instant::now() + Duration::from_secs(8),
            0,
        );
        assert_eq!(
            std::fs::read_to_string(fake.path().join("events")).unwrap(),
            "auth\nissue\n"
        );
        fake.assert_foreground_duplicate_refusal();
        service.finished(&script);
    }
}

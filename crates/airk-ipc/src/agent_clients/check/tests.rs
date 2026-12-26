// SPDX-License-Identifier: Apache-2.0
//! Each stage fails once, against a stand-in of `/mcp` on a loopback port and
//! private client folders. Every reply and every settings file is written out
//! here. The stand-in keeps what it received, so a test also sees that nothing
//! was sent.
use super::*;
use crate::agent_clients::{UserEnv, tests::support};
use std::{
    fs,
    net::TcpListener,
    sync::{Arc, Mutex},
};

const INDEX: &str = "idx_01010101010101010101010101010101";
const OTHER: &str = "idx_02020202020202020202020202020202";
const ROOT: &str = "src_03030303030303030303030303030303";
const REVISION: &str = "airk-r1:02020202020202020202020202020202:4:0505050505050505050505050505050505050505050505050505050505050505";
const LATER: &str = "airk-r1:02020202020202020202020202020202:5:0606060606060606060606060606060606060606060606060606060606060606";
const TOOLS: [&str; 6] = [
    "search_code",
    "find_symbols",
    "project_overview",
    "read_source",
    "relations",
    "history",
];
const HASH: &str = "0404040404040404040404040404040404040404040404040404040404040404";

/// One received request: the verb, the scope header, and the method or tool.
type Seen = (String, Option<String>, String);
type Answers = dyn Fn(&str, &Value) -> Value + Send + Sync;

struct Server {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    /// `answers` gives the tool result of a call; the rest is a plain MCP
    /// session with six tools.
    fn start(answers: impl Fn(&str, &Value) -> Value + Send + Sync + 'static) -> Self {
        Self::offering(offer(&TOOLS), answers)
    }

    /// As [`Self::start`], with this answer to `tools/list`.
    fn offering(
        tools: Value,
        answers: impl Fn(&str, &Value) -> Value + Send + Sync + 'static,
    ) -> Self {
        let every = move |what: &str, arguments: &Value| match what {
            "tools/list" => tools.clone(),
            _ => answers(what, arguments),
        };
        Self::serve(move |stream, seen| speak(stream, seen, &every))
    }

    fn serve(each: impl Fn(TcpStream, &Mutex<Vec<Seen>>) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                each(stream.unwrap(), &kept);
            }
        });
        Self { port, seen }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn asked(&self) -> Vec<String> {
        self.seen().into_iter().map(|(_, _, what)| what).collect()
    }
}

use std::{
    io::{Read, Write},
    net::TcpStream,
};

fn offer(names: &[&str]) -> Value {
    json!({"tools": names.iter().map(|name| json!({"name": name})).collect::<Vec<_>>()})
}

fn speak(mut stream: TcpStream, seen: &Mutex<Vec<Seen>>, answers: &Answers) {
    let mut received = Vec::new();
    let mut buffer = [0; 4096];
    let (head, length) = loop {
        let count = stream.read(&mut buffer).unwrap_or(0);
        if count == 0 {
            return;
        }
        received.extend_from_slice(&buffer[..count]);
        let text = String::from_utf8_lossy(&received).into_owned();
        if let Some((head, _)) = text.split_once("\r\n\r\n") {
            let length: usize = field(head, "content-length").unwrap().parse().unwrap();
            if received.len() >= head.len() + 4 + length {
                break (head.to_owned(), length);
            }
        }
    };
    let verb = head.split(' ').next().unwrap().to_owned();
    assert!(field(&head, "authorization").is_none(), "{head}");
    let body: Value =
        serde_json::from_slice(&received[received.len() - length..]).unwrap_or_default();
    let method = body["method"].as_str().unwrap_or_default();
    let what = body["params"]["name"].as_str().unwrap_or(method);
    seen.lock()
        .unwrap()
        .push((verb.clone(), field(&head, "x-airk-scope"), what.to_owned()));
    let result = match method {
        "initialize" => json!({"protocolVersion": "2025-11-25", "capabilities": {"tools": {}},
            "serverInfo": {"name": "airk", "version": "1.10.0"}}),
        "tools/list" => answers(what, &body["params"]),
        "tools/call" => answers(what, &body["params"]["arguments"]),
        _ => {
            let _ = stream.write_all(b"HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\n\r\n");
            return;
        }
    };
    let reply = json!({"jsonrpc": "2.0", "id": body["id"], "result": result}).to_string();
    // As the service sends it: an event stream in chunks.
    let event = format!(": ready\n\nevent: message\ndata: {reply}\n\n");
    let (first, second) = event.split_at(event.len() / 2);
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nmcp-session-id: s-1\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n{first}\r\n",
        first.len()
    );
    let _ = stream.flush();
    let _ = write!(stream, "{:x}\r\n{second}\r\n0\r\n\r\n", second.len());
}

fn field(head: &str, name: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (field, value) = line.split_once(": ")?;
        field.eq_ignore_ascii_case(name).then(|| value.to_owned())
    })
}

fn success(content: Value) -> Value {
    json!({"content": [{"type": "text", "text": content.to_string()}],
        "structuredContent": content, "isError": false})
}

fn refusal(code: &str) -> Value {
    json!({"content": [], "isError": true,
        "structuredContent": {"error": {"code": code, "message": "m", "retryable": false}}})
}

fn citation(revision: &str, start: u64, end: u64) -> Value {
    json!({"at": {"index_id": INDEX, "source_root_id": ROOT, "path": "src/csv.rs"},
        "revision": revision, "content_hash": HASH,
        "location": {"Lines": {"start": start, "end": end}}})
}

/// The status of one readable folder with the given freshness and gaps.
/// A folder that gave no evidence makes the summary unknown.
fn status(state: &str, gaps: Value) -> Value {
    let partial = gaps.as_array().is_some_and(|gaps| !gaps.is_empty());
    let unread = gaps.to_string().contains("member_unavailable");
    let mut status = json!({
        "scope": "group:Payments",
        "members": [{"index_id": INDEX, "name": "Ledger", "revision": REVISION}],
        "selection": {"include": [{"mode": "subtree",
            "at": {"index_id": INDEX, "source_root_id": ROOT, "path": ""}}]},
        "coverage": if partial { "partial" } else { "complete" },
        "index_freshness": if unread { "unknown" } else { state },
        "folders": [{"index_id": INDEX, "describes": "folder", "state": state,
            "checked_unix_ms": 1_766_000_000_000_u64}],
    });
    if partial {
        status["coverage_gaps"] = gaps;
    }
    if state == "unknown" {
        status["folders"][0]["reason"] = "unwatched".into();
    }
    status
}

fn overview(status: Value, citations: Value) -> Value {
    let claims: Vec<Value> = match citations.as_array() {
        Some(citations) if !citations.is_empty() => vec![json!({
            "section": "components",
            "subject": {"kind": "component",
                "at": {"index_id": INDEX, "source_root_id": ROOT, "path": "src"}, "name": "exporter"},
            "statement": {"kind": "property", "property": "declared_version", "value": "1.2"},
            "basis": "observed", "rule": {"id": "cargo.package", "version": 1},
            "citations": citations,
        })],
        _ => Vec::new(),
    };
    success(
        json!({"status": status, "result": {"op": "overview", "output": {
            "schema": "airk.profile/1", "member_total": {"kind": "exact", "count": 1},
            "claims": claims,
            "sections": [{"section": "components", "shown": claims.len(),
                "total": {"kind": "exact", "count": claims.len()}}],
        }}}),
    )
}

fn read(revision: &str, text: &str) -> Value {
    lines_read(revision, text, 89)
}

/// The cited lines 87 to 89, as far as `end`.
fn lines_read(revision: &str, text: &str, end: u64) -> Value {
    success(
        json!({"status": status("current", json!([])), "result": {"op": "read", "output": {
            "kind": "code",
            "at": {"index_id": INDEX, "source_root_id": ROOT, "path": "src/csv.rs"},
            "path": "src/csv.rs", "language": "rust", "lines": {"start": 87, "end": end},
            "total_lines": 120, "truncated": end < 89, "text": text, "verification": "matched",
            "citation": citation(revision, 87, end),
        }}}),
    )
}

/// A healthy AIRK with one cited passage.
fn healthy(tool: &str, arguments: &Value) -> Value {
    match tool {
        "project_overview" => {
            assert_eq!(arguments, &json!({"brief": true}));
            overview(
                status("current", json!([])),
                json!([citation(REVISION, 87, 89)]),
            )
        }
        "read_source" => {
            assert_eq!(arguments, &json!({"path": "src/csv.rs", "lines": "87:89"}));
            read(REVISION, "a\nb\nc")
        }
        other => panic!("{other}"),
    }
}

/// Codex in a private home. Nothing of the account is read.
struct Home {
    folder: tempfile::TempDir,
    settings: ClientSettings,
}

impl Home {
    fn new(config: &str) -> Self {
        let folder = support::folder();
        let home = folder.path().to_str().unwrap().to_owned();
        fs::create_dir(folder.path().join(".codex")).unwrap();
        fs::write(folder.path().join(".codex/config.toml"), config).unwrap();
        Self {
            settings: ClientSettings::new(UserEnv {
                home: Some(home),
                ..UserEnv::default()
            }),
            folder,
        }
    }

    fn with(url: &str) -> Self {
        Self::having(url, "")
    }

    /// The entry with these further lines of its table.
    fn having(url: &str, more: &str) -> Self {
        Self::new(&format!(
            "[mcp_servers.airk]\nurl = \"{url}\"\n{more}\n[mcp_servers.airk.http_headers]\nX-AIRK-Scope = \"Payments\"\n"
        ))
    }

    fn check(&self, service: &str) -> ConnectionReport {
        self.explained(service, &|_| None, Duration::from_secs(20))
    }

    fn explained(
        &self,
        service: &str,
        cause: &dyn Fn(IndexId) -> Option<IndexCause>,
        time: Duration,
    ) -> ConnectionReport {
        let path = self.folder.path().join(".codex/config.toml");
        let before = fs::read(&path).unwrap();
        let report = self
            .settings
            .check(Test {
                client: Client::Codex,
                project: None,
                service: Ok(Some(service.into())),
                cause,
                deadline: Instant::now() + time,
            })
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), before, "the test wrote the file");
        report
    }
}

/// The five stages as `state code`. A stage after the first that did not pass
/// is skipped, whatever the reason was.
fn stages(report: &ConnectionReport) -> Vec<String> {
    let names: Vec<_> = report.stages.iter().map(|stage| stage.stage).collect();
    assert_eq!(names, Stage::ALL);
    report
        .stages
        .iter()
        .map(|stage| {
            let state = serde_json::to_value(stage.state).unwrap();
            assert!(stage.state != StageState::Failed || stage.next.is_some());
            format!("{} {}", state.as_str().unwrap(), stage.code)
        })
        .collect()
}

/// `passed` stages, then the one that ended the test, then only skipped ones.
#[track_caller]
fn ends(report: &ConnectionReport, passed: &[&str], ended: &str) {
    let mut expected: Vec<String> = passed.iter().map(|code| format!("passed {code}")).collect();
    expected.push(ended.into());
    expected.resize(5, "skipped not_reached".into());
    assert_eq!(stages(report), expected, "{report:#?}");
    assert!(!report.verified);
    assert_eq!(report.citation, None);
}

const REACHED: [&str; 2] = ["service_running", "endpoint_matched"];

#[test]
fn a_connection_passes_with_one_citation_that_opened_again() {
    let server = Server::start(healthy);
    let report = Home::with(&server.url()).check(&server.url());
    assert_eq!(
        stages(&report),
        [
            "passed service_running",
            "passed endpoint_matched",
            "passed default_available",
            "passed index_ready",
            "passed citation_read",
        ]
    );
    assert!(report.verified);
    assert_eq!(report.server_key.as_deref(), Some("airk"));
    assert_eq!(report.url.as_deref(), Some(&*server.url()));
    assert_eq!(report.configured_scope.as_deref(), Some("Payments"));
    assert_eq!(report.tools, Some(6));
    assert_eq!(
        report.location,
        Some(TestedLocation {
            kind: LocationKind::Group,
            name: "Payments".into(),
            folders: 1,
        })
    );
    assert_eq!(
        report.citation,
        Some(OpenedCitation {
            path: "src/csv.rs".into(),
            lines: Some(LineRange { start: 87, end: 89 }),
        })
    );
    // Every request carries the client's scope, and the session is closed.
    let seen = server.seen();
    assert!(
        seen.iter()
            .all(|(_, scope, _)| scope.as_deref() == Some("Payments"))
    );
    assert_eq!(
        server.asked(),
        [
            "initialize",
            "notifications/initialized",
            "tools/list",
            "project_overview",
            "read_source",
            "",
        ]
    );
    assert_eq!(seen[5].0, "DELETE");
}

#[test]
fn a_service_that_does_not_run_ends_the_test_before_the_file_is_read() {
    let home = Home::new("this is no TOML = = =");
    let report = home
        .settings
        .check(Test {
            client: Client::Codex,
            project: None,
            service: Err(Ended::failed(
                "service_stopped",
                "AIRK was stopped and stays off until you start it.",
                "Start it with: airk service start",
            )),
            cause: &|_| None,
            deadline: Instant::now() + Duration::from_secs(5),
        })
        .unwrap();
    ends(&report, &[], "failed service_stopped");
    assert_eq!(report.server_key, None);
    assert_eq!(report.url, None);
}

#[test]
fn an_entry_that_the_client_cannot_use_is_named_and_nothing_is_sent() {
    let server = Server::start(|_, _| panic!("asked"));
    let url = server.url();
    let entry = |rest: &str| format!("[mcp_servers.airk]\nurl = \"{url}\"\n{rest}");
    let cases = [
        ("secret = \"hunter2".to_owned(), "client_file_unreadable"),
        (String::new(), "client_entry_missing"),
        (
            "[mcp_servers.github]\nurl = \"http://127.0.0.1:1/mcp\"\n".into(),
            "client_entry_missing",
        ),
        (
            entry(&format!("[mcp_servers.airk-2]\nurl = \"{url}\"\n")),
            "client_entry_ambiguous",
        ),
        (entry("enabled = false\n"), "client_entry_disabled"),
        (
            entry("bearer_token_env_var = \"AIRK_MCP_TOKEN\"\n"),
            "client_entry_outdated",
        ),
        (
            entry("").replace("http://", "https://"),
            "client_entry_outdated",
        ),
        (
            entry("http_headers = { \"X-AIRK-Scope\" = \"a\\r\\nX-Other: b\" }\n"),
            "client_entry_outdated",
        ),
        (
            entry("http_headers = { \"X-AIRK-Scope\" = \"a\", \"x-airk-scope\" = \"b\" }\n"),
            "client_entry_outdated",
        ),
    ];
    for (config, code) in cases {
        let report = Home::new(&config).check(&url);
        ends(&report, &["service_running"], &format!("failed {code}"));
        assert!(!format!("{report:?}").contains("hunter2"));
    }
    assert_eq!(server.seen(), []);
}

/// The address of the client leads to another program. Nothing is sent there.
#[test]
fn another_address_than_the_services_own_gets_no_request() {
    let foreign = Server::start(|_, _| panic!("asked"));
    let service = Server::start(healthy);
    let report = Home::with(&foreign.url()).check(&service.url());
    ends(&report, &["service_running"], "failed endpoint_mismatch");
    let message = &report.stages[1].message;
    assert!(message.contains(&foreign.url()) && message.contains(&service.url()));
    assert_eq!(foreign.seen(), []);
    assert_eq!(service.seen(), []);
}

#[test]
fn an_address_without_a_working_airk_is_told_apart() {
    let reply = |text: &'static [u8]| {
        Server::serve(move |mut stream, seen| {
            let _ = stream.read(&mut [0; 4096]);
            seen.lock().unwrap().push(Seen::default());
            let _ = stream.write_all(text);
        })
    };
    let hello = |status: &str, name: &str| -> &'static [u8] {
        let hello = json!({"jsonrpc": "2.0", "id": 1,
            "result": {"serverInfo": {"name": name, "version": "1"}}})
        .to_string();
        format!(
            "HTTP/1.1 {status}\r\nlocation: http://127.0.0.1:1/mcp\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{hello}",
            hello.len(),
        )
        .leak()
        .as_bytes()
    };
    for (server, code) in [
        (reply(hello("302 Found", "airk")), "endpoint_foreign"),
        (reply(b"SSH-2.0-OpenSSH_9.9\r\n"), "endpoint_foreign"),
        (reply(hello("200 OK", "other")), "endpoint_foreign"),
        (reply(b""), "endpoint_unanswered"),
    ] {
        let report = Home::with(&server.url()).check(&server.url());
        ends(&report, &["service_running"], &format!("failed {code}"));
        assert_eq!(server.seen().len(), 1, "its first answer ends the test");
    }
    // A port on which nobody listens any more.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let url = format!("http://127.0.0.1:{port}/mcp");
    let report = Home::with(&url).check(&url);
    ends(&report, &["service_running"], "failed endpoint_unanswered");
}

/// A listener that accepts and says nothing, and one that never ends its
/// answer, both end by the limits of the test.
#[test]
fn a_silent_or_endless_listener_ends_by_the_limits() {
    let silent = Server::serve(|stream, _| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            drop(stream);
        });
    });
    let started = Instant::now();
    let time = Duration::from_millis(1500);
    let report = Home::with(&silent.url()).explained(&silent.url(), &|_| None, time);
    ends(&report, &["service_running"], "failed endpoint_unanswered");
    assert!(
        report.stages[1]
            .message
            .contains("in the time of this test")
    );
    assert!(started.elapsed() < Duration::from_secs(10));

    let endless = Server::serve(|mut stream, _| {
        let _ = stream.read(&mut [0; 4096]);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n");
        while stream.write_all(&[b'x'; 65536]).is_ok() {}
    });
    let report = Home::with(&endless.url()).check(&endless.url());
    ends(&report, &["service_running"], "failed endpoint_foreign");
}

/// A socket timer can end before the clock reaches the limit that it was set
/// from. A cancelled session stands in for that: its wait ends with the same
/// fault while the clock is still short of the limit, however busy the machine
/// is. The limit that was in force decides what the fault says.
#[test]
fn a_wait_that_ends_early_is_named_by_the_limit_that_was_in_force() {
    let cancelled = Cancellation::default();
    cancelled.cancel();
    // The first answer has its own, shorter limit, when the test has more time.
    for (time, fault) in [
        (Duration::from_secs(5), Fault::Deadline),
        (TIME, Fault::Silent),
    ] {
        let opened = Session::open(1, None, Instant::now() + time, cancelled.clone());
        assert_eq!(opened.err(), Some(fault), "{time:?}");
    }
}

/// A complete answer over a limit is no answer, also when it arrives at once.
#[test]
fn an_answer_over_a_limit_is_never_accepted() {
    for (head, body) in [(17 << 10, 0), (0, 2 << 20)] {
        let server = Server::serve(move |mut stream, seen| {
            let _ = stream.read(&mut [0; 4096]);
            seen.lock().unwrap().push(Seen::default());
            let hello = json!({"jsonrpc": "2.0", "id": 1, "result": {"serverInfo":
                {"name": "airk", "version": "1"}, "rest": "x".repeat(body)}})
            .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nx-more: {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{hello}",
                "x".repeat(head),
                hello.len()
            );
        });
        let report = Home::with(&server.url()).check(&server.url());
        ends(&report, &["service_running"], "failed endpoint_foreign");
        assert_eq!(server.seen().len(), 1, "the first reply must be refused");
    }
}

/// A complete event can arrive before its chunk finishes. The announced
/// length still has to be within the reply budget before using that event.
#[test]
fn an_event_in_an_oversized_chunk_is_never_accepted() {
    for (chunk_size, accepted) in [(1 << 20, true), ((1 << 20) + 1, false)] {
        let server = Server::serve(move |mut stream, _| {
            let _ = stream.read(&mut [0; 4096]);
            let event = json!({"jsonrpc": "2.0", "id": 1,
                "result": {"serverInfo": {"name": "airk"}}});
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n{chunk_size:x}\r\ndata: {event}\n\n"
            );
        });
        let result = Session::open(
            server.port,
            None,
            Instant::now() + Duration::from_secs(5),
            Cancellation::default(),
        );
        if accepted {
            assert!(result.is_ok());
        } else {
            assert!(matches!(result, Err(Fault::NotAirk)));
        }
    }
}

#[test]
fn announcing_a_reply_over_the_budget_refuses_the_first_event() {
    for chunked in [false, true] {
        let server = Server::serve(move |mut stream, _| {
            let _ = stream.read(&mut [0; 4096]);
            let event = json!({"jsonrpc": "2.0", "id": 1,
                "result": {"serverInfo": {"name": "airk"}}});
            if chunked {
                let padding = format!(":{}\n\n", "a".repeat((600 << 10) - 3));
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n{padding}\r\n{:x}\r\ndata: {event}\n\n",
                    padding.len(),
                    600 << 10,
                );
            } else {
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: 1048577\r\n\r\ndata: {event}\n\n"
                );
            }
        });
        let result = Session::open(
            server.port,
            None,
            Instant::now() + Duration::from_secs(5),
            Cancellation::default(),
        );
        assert!(matches!(result, Err(Fault::NotAirk)), "chunked={chunked}");
    }
}

#[test]
fn an_expired_endpoint_lookup_is_reported_as_a_deadline() {
    let home = Home::with("http://127.0.0.1:1/mcp");
    let report = home
        .settings
        .check(Test {
            client: Client::Codex,
            project: None,
            service: Ok(None),
            cause: &|_| None,
            deadline: Instant::now(),
        })
        .unwrap();
    ends(&report, &["service_running"], "failed endpoint_unanswered");
    assert!(
        report.stages[1]
            .message
            .contains("in the time of this test"),
        "{report:#?}"
    );
}

/// The test calls two tools, so an address that lacks one proves nothing.
#[test]
fn an_address_without_the_two_tools_fails_and_gets_no_question() {
    let error = json!({"error": "no tools"});
    let lists = [
        offer(&[]),
        error,
        json!({"tools": "all"}),
        offer(&["search_code", "read_source"]),
        offer(&["project_overview", "read_source_2"]),
    ];
    for list in lists {
        let server = Server::offering(list, |_, _| panic!("asked"));
        let report = Home::with(&server.url()).check(&server.url());
        ends(
            &report,
            &["service_running"],
            "failed endpoint_tools_missing",
        );
    }
}

/// A setting of the client decides which tools it uses. AIRK reads only the
/// documented ones, and an unknown field is no reason.
#[test]
fn a_setting_that_hides_a_tool_is_named_and_the_test_goes_no_further() {
    for (more, setting) in [
        ("enabled_tools = []\n", "enabled_tools"),
        ("enabled_tools = [\"read_source\"]\n", "enabled_tools"),
        ("enabled_tools = \"read_source\"\n", "enabled_tools"),
        (
            "disabled_tools = [\"project_overview\"]\n",
            "disabled_tools",
        ),
        (
            "enabled_tools = [\"project_overview\", \"read_source\"]\ndisabled_tools = [\"read_source\"]\n",
            "disabled_tools",
        ),
    ] {
        let server = Server::start(|_, _| panic!("asked"));
        let report = Home::having(&server.url(), more).check(&server.url());
        ends(&report, &REACHED, "not_testable client_hides_tools");
        assert!(report.stages[2].message.contains(setting), "{report:#?}");
    }
    for more in [
        "enabled_tools = [\"project_overview\", \"read_source\"]\n",
        "disabled_tools = [\"history\"]\n",
        "hidden_tools = [\"read_source\"]\n",
    ] {
        let server = Server::start(healthy);
        let report = Home::having(&server.url(), more).check(&server.url());
        assert!(report.verified, "{report:#?}");
    }
    let fields = |text: Value| text.as_object().unwrap().clone();
    let both = json!(["read_source", "project_overview"]);
    for (agent, entry, hidden) in [
        (Agent::CopilotCli, json!({"tools": ["*"]}), None),
        (Agent::CopilotCli, json!({"tools": both}), None),
        (Agent::CopilotCli, json!({"tools": []}), Some("tools")),
        (Agent::CopilotCli, json!({}), Some("tools")),
        (
            Agent::Antigravity,
            json!({"enabledTools": ["read_source"]}),
            Some("enabledTools"),
        ),
        (
            Agent::Antigravity,
            json!({"enabledTools": both, "disabledTools": ["read_source"]}),
            Some("disabledTools"),
        ),
        (Agent::Antigravity, json!({"disabledTools": []}), None),
        // No documented setting of these clients.
        (Agent::Claude, json!({"tools": []}), None),
        (Agent::Copilot, json!({"tools": []}), None),
        (Agent::Grok, json!({"enabled_tools": []}), None),
    ] {
        assert_eq!(hidden_by(agent, &fields(entry)), hidden, "{agent:?}");
    }
}

/// A folder that is off for agents and a removed default have one answer,
/// because the agent route has one. It names no folder.
#[test]
fn a_default_that_agents_may_not_read_is_one_answer_without_a_name() {
    let server = Server::start(|tool, _| {
        assert_eq!(tool, "project_overview");
        refusal("scoped_read_unavailable")
    });
    let report = Home::with(&server.url()).check(&server.url());
    ends(&report, &REACHED, "failed default_unavailable");
    assert_eq!(report.location, None);
    let access = &report.stages[2];
    assert!(!format!("{access:?}").contains("Payments"));
    assert_eq!(
        access.next.as_deref(),
        Some("In Admin, check \"Default search location\" and \"Available to AI agents\".")
    );
    // One question, and no second scope.
    assert_eq!(server.asked()[3..], ["project_overview", ""]);
}

#[test]
fn an_entry_without_a_default_is_not_testable_and_no_folder_is_asked() {
    let server = Server::start(|_, _| panic!("asked"));
    let url = server.url();
    let report = Home::new(&format!("[mcp_servers.airk]\nurl = \"{url}\"\n")).check(&url);
    ends(&report, &REACHED, "not_testable default_not_set");
    assert_eq!(report.configured_scope, None);
}

#[test]
fn an_answer_that_is_no_refusal_of_the_location_proves_nothing() {
    for answer in [refusal("registry_busy"), success(json!({"new": 1}))] {
        let server = Server::start(move |_, _| answer.clone());
        let report = Home::with(&server.url()).check(&server.url());
        ends(&report, &REACHED, "not_testable read_failed");
    }
}

/// A location without evidence: every folder of it is only a gap.
fn without_index() -> Value {
    json!({
        "scope": "folder:Ledger", "members": [],
        "selection": {"include": []}, "coverage": "partial",
        "coverage_gaps": [
            {"reason": "member_unavailable", "index_id": INDEX},
            {"reason": "member_unavailable", "index_id": OTHER}],
        "index_freshness": "unknown",
    })
}

#[test]
fn a_location_without_an_index_says_why_as_far_as_it_is_known() {
    let server = Server::start(|tool, _| {
        assert_eq!(tool, "project_overview");
        overview(without_index(), json!([]))
    });
    let home = Home::with(&server.url());
    let index: IndexId = INDEX.parse().unwrap();
    for (first, second, code) in [
        (
            Some(IndexCause::Missing),
            Some(IndexCause::Missing),
            "index_missing",
        ),
        (
            Some(IndexCause::Missing),
            Some(IndexCause::Pending),
            "index_pending",
        ),
        (Some(IndexCause::Missing), None, "index_unreadable"),
        (None, None, "index_unreadable"),
    ] {
        let cause = |id: IndexId| if id == index { first } else { second };
        let report = home.explained(&server.url(), &cause, Duration::from_secs(20));
        ends(
            &report,
            &[&REACHED[..], &["default_available"]].concat(),
            &format!("failed {code}"),
        );
        assert_eq!(report.location.as_ref().unwrap().folders, 2);
    }
}

/// Such an index still answers, so the test goes on and says what is missing.
#[test]
fn a_partial_or_outdated_index_passes_with_its_own_code() {
    let gap = |gap: Value| json!([gap]);
    let failed = json!({"reason": "extraction_failed", "index_id": INDEX, "files": 2});
    let unsupported = json!({"reason": "unsupported_format", "index_id": INDEX, "files": 3});
    let withheld = json!({"reason": "unsupported_format", "index_id": INDEX});
    for (state, gaps, access, code) in [
        ("current", gap(failed), "default_available", "index_partial"),
        (
            "current",
            gap(json!({"reason": "scan_incomplete", "index_id": INDEX})),
            "default_available",
            "index_partial",
        ),
        (
            "current",
            gap(unsupported),
            "default_available",
            "index_partial",
        ),
        (
            "current",
            gap(withheld.clone()),
            "default_available",
            "index_partial",
        ),
        (
            "current",
            gap(json!({"reason": "left_out_for_size", "index_id": INDEX,
                "folders": 1, "paths": ["runs"]})),
            "default_available",
            "index_partial",
        ),
        (
            "current",
            gap(json!({"reason": "restricted"})),
            "default_partial",
            "index_ready",
        ),
        (
            "changes_detected",
            json!([]),
            "default_available",
            "index_outdated",
        ),
        (
            "refreshing",
            json!([]),
            "default_available",
            "index_outdated",
        ),
        (
            "unknown",
            json!([]),
            "default_available",
            "index_unverified",
        ),
    ] {
        let known = gaps != gap(withheld.clone());
        let status = status(state, gaps);
        let server = Server::start(move |tool, _| match tool {
            "project_overview" => overview(status.clone(), json!([citation(REVISION, 87, 89)])),
            _ => read(REVISION, "a"),
        });
        let report = Home::with(&server.url()).check(&server.url());
        assert!(report.verified, "{report:#?}");
        assert_eq!(report.stages[2].code, access);
        assert_eq!(report.stages[3].code, code);
        assert_eq!(report.stages[3].next.is_some(), code != "index_ready");
        let message = &report.stages[3].message;
        assert_eq!(!message.contains("may leave out"), known, "{message}");
        // Being current is no proof that every saved file is in the index.
        assert!(!message.contains("saved files"), "{message}");
    }
}

#[test]
fn a_running_airk_without_a_citation_proves_no_retrieval() {
    let server = Server::start(|tool, _| {
        assert_eq!(tool, "project_overview");
        overview(status("current", json!([])), json!([]))
    });
    let report = Home::with(&server.url()).check(&server.url());
    let passed = [&REACHED[..], &["default_available", "index_ready"]].concat();
    ends(&report, &passed, "not_testable no_citation");
}

#[test]
fn a_citation_must_open_as_the_same_text_of_the_same_index() {
    let passed = [&REACHED[..], &["default_available", "index_ready"]].concat();
    let mut other_text = read(REVISION, "a\nb\nc");
    other_text["structuredContent"]["result"]["output"]["citation"]["content_hash"] =
        HASH.replace('4', "7").into();
    let cited_place = citation(REVISION, 87, 89);
    let outline = success(json!({
        "status": status("current", json!([])),
        "result": {"op": "read", "output": {
            "kind": "outline", "at": cited_place["at"], "path": "src/csv.rs",
            "language": "Rust", "revision": REVISION, "content_hash": HASH,
            "entries": [], "total": {"kind": "exact", "count": 0},
            "verification": "matched"
        }},
    }));
    for (cited, answer, code) in [
        (REVISION, read(LATER, "a\nb\nc"), "citation_failed"),
        (REVISION, other_text, "citation_failed"),
        (REVISION, outline, "citation_failed"),
        (REVISION, read(REVISION, ""), "citation_failed"),
        // The overview cites another state than the one that it read.
        (LATER, read(LATER, "a\nb\nc"), "citation_failed"),
        (REVISION, refusal("index_unavailable"), "read_failed"),
    ] {
        let server = Server::start(move |tool, _| match tool {
            "read_source" => answer.clone(),
            _ => overview(
                status("current", json!([])),
                json!([citation(cited, 87, 89)]),
            ),
        });
        let report = Home::with(&server.url()).check(&server.url());
        ends(&report, &passed, &format!("failed {code}"));
    }
}

/// The reply has a limit, so a long passage can end early. The report names
/// what came back and nothing more.
#[test]
fn the_report_names_the_lines_that_came_back() {
    for (end, came) in [(88, Some(88)), (87, Some(87)), (90, None), (86, None)] {
        let server = Server::start(move |tool, arguments| match tool {
            "read_source" => lines_read(REVISION, "a", end),
            _ => healthy(tool, arguments),
        });
        let report = Home::with(&server.url()).check(&server.url());
        assert_eq!(report.verified, came.is_some());
        assert_eq!(
            report.citation.map(|opened| opened.lines),
            came.map(|end| Some(LineRange { start: 87, end }))
        );
    }
}

fn slide(text: &str) -> Value {
    success(
        json!({"status": status("current", json!([])), "result": {"op": "read", "output": {
            "kind": "document",
            "schema": "airk.agent.document/2", "path": "docs/plan.pptx", "revision": REVISION,
            "outcome": "found", "truncated": false, "indexed_detail_limited": false,
            "locations": [{"text": text, "start_line": 1, "end_line": 2, "location": {"Slide": {"number": 4}}}],
        }}}),
    )
}

/// A document reply has no source root and no hash. Its result says less, and a
/// place with lines is tried first.
#[test]
fn a_document_proves_a_place_and_not_the_same_text() {
    let document = || {
        let mut document = citation(REVISION, 1, 1);
        document["at"]["path"] = "docs/plan.pptx".into();
        document["location"] = json!({"Slide": {"number": 4}});
        document
    };
    let server = Server::start(move |tool, arguments| match tool {
        "read_source" => {
            assert_eq!(arguments, &json!({"path": "docs/plan.pptx", "slide": 4}));
            slide("Rollout")
        }
        _ => overview(status("current", json!([])), json!([document()])),
    });
    let report = Home::with(&server.url()).check(&server.url());
    assert!(report.verified, "{report:#?}");
    assert_eq!(report.stages[4].code, "citation_located");
    assert!(!report.stages[4].message.contains("same text"));
    assert_eq!(report.citation.unwrap().lines, None);

    let server = Server::start(move |tool, arguments| match tool {
        "project_overview" => overview(
            status("current", json!([])),
            json!([document(), citation(REVISION, 87, 89)]),
        ),
        _ => healthy(tool, arguments),
    });
    let report = Home::with(&server.url()).check(&server.url());
    assert_eq!(report.stages[4].code, "citation_read", "{report:#?}");
}

/// With several folders the name of the folder decides between equal paths.
#[test]
fn a_location_with_several_folders_names_the_folder_of_the_citation() {
    let server = Server::start(|tool, arguments| match tool {
        "project_overview" => overview(
            status(
                "current",
                json!([{"reason": "member_unavailable", "index_id": OTHER}]),
            ),
            json!([citation(REVISION, 87, 89)]),
        ),
        _ => {
            assert_eq!(arguments["path"], "Ledger:src/csv.rs");
            read(REVISION, "a")
        }
    });
    let report = Home::with(&server.url()).check(&server.url());
    assert!(report.verified, "{report:#?}");
    assert_eq!(report.stages[3].code, "index_partial");
    assert_eq!(report.location.unwrap().folders, 2);
}

// SPDX-License-Identifier: Apache-2.0
//! Which installation check each kind of command performs, against a private
//! installation and a private control endpoint that records what it received.
use super::{Io, VERSION, run};
use crate::install::{tests::managed_windows_fixture, with_fixture_pointer};
use airk_core::{identity::Incarnation, service::ControlRequest};
use airk_ipc::endpoint::{
    Listener, current_user, endpoint, prepare_root, read_message, write_message,
};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};

/// SHA-256 of the fixture's `service image`.
const SERVICE_SHA256: &str = "5dc8bfe606f72f6c1ec82f6b87a0d744d6e33dd4a44aae2ca4f7675bd478d535";
/// SHA-256 of `SERVICE IMAGE`: other content of the recorded size.
const CHANGED_SHA256: &str = "e3390f0c3d108a3b17cbbb1827f8ae8abb627170dea17dd880e8ba936cde6181";
const INSTANCE: &str = "11111111111111111111111111111111";
const REPLACEMENT: &str = "22222222222222222222222222222222";
const WAIT: Duration = Duration::from_secs(60);

/// Any client but the running test program. Commands that name the installed
/// pair refuse it; commands that only ask the service do not compare it.
const OTHER_CLIENT: &[u8] = b"another airk";

fn this_client() -> Vec<u8> {
    std::fs::read(std::env::current_exe().unwrap()).unwrap()
}

fn health(version: &str, executable: &str) -> Value {
    json!({"status": "health", "observation": {
        "logs": {"available": false, "dropped_records": 0, "write_failures": 0},
        "version": version, "protocol": airk_core::service::PROTOCOL_VERSION,
        "instance": INSTANCE, "process_id": 1, "executable_sha256": executable,
        "user": current_user().unwrap(), "uptime_ms": 0,
        "policy": {"service": INSTANCE, "accepting": true, "projects": 0,
                   "draining_projects": 0, "pending_connections": 0,
                   "allocated": {"concurrent_queries": 0, "response_bytes": 0},
                   "active_queries": 0, "reserved_response_bytes": 0}
    }})
}

struct Outcome {
    code: u8,
    stdout: String,
    stderr: String,
    /// Each request: its method and the instance it was fenced to.
    received: Vec<(String, Option<Incarnation>)>,
    /// The same requests in full.
    bodies: Vec<Value>,
}

/// The error of a public command, from its one document on stdout, or of a
/// private one, from its one line on stderr.
fn error_of(stdout: &str, stderr: &str) -> Value {
    if stderr.is_empty() {
        let document: Value = serde_json::from_str(stdout)
            .unwrap_or_else(|_| panic!("expected one document: {stdout}"));
        assert_eq!(document["ok"], false, "{stdout}");
        return document["error"].clone();
    }
    assert!(stdout.is_empty(), "{stdout}");
    serde_json::from_str(stderr).unwrap_or_else(|_| panic!("expected one error line: {stderr}"))
}

/// The data of a public command that succeeded.
fn data_of(stdout: &str) -> Value {
    let document: Value = serde_json::from_str(stdout).unwrap();
    assert_eq!(document["ok"], true, "{stdout}");
    document["data"].clone()
}

impl Outcome {
    fn error(&self) -> Value {
        error_of(&self.stdout, &self.stderr)
    }

    fn methods(&self) -> Vec<&str> {
        self.received.iter().map(|(name, _)| &**name).collect()
    }
}

type Signature = Result<(), (String, String)>;

/// The refusal of a pair whose content matches the record but whose signature
/// does not verify.
fn bad_signature() -> Signature {
    Err((
        "signature_unverified".into(),
        "fixture signature refusal".into(),
    ))
}

fn execute(pointer: &Path, arguments: &[&str]) -> (u8, String, String) {
    execute_with(pointer, arguments, b"", Ok(()))
}

fn execute_with(
    pointer: &Path,
    arguments: &[&str],
    mut input: &[u8],
    signature: Signature,
) -> (u8, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = Io {
        read_attempt: None,
        stdin: &mut input,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    // A private command keeps its bare document and takes no `--json`.
    let json: &[&str] = if arguments.first() == Some(&"--output") {
        &[]
    } else {
        &["--json"]
    };
    let line = std::iter::once(&"airk")
        .chain(arguments)
        .chain(json)
        .map(OsString::from)
        .collect();
    let code = with_fixture_pointer(pointer, signature, || run(line, &mut io));
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

/// The control endpoint of `state`. Windows keeps the pipe of an earlier
/// [`exchange`] until the runtime has seen its last wait end.
async fn listen(state: &Path) -> Listener {
    let address = endpoint(state, "control").unwrap();
    tokio::time::timeout(WAIT, async {
        loop {
            match Listener::bind(&address) {
                Ok(listener) => break listener,
                Err(_) => tokio::task::yield_now().await,
            }
        }
    })
    .await
    .expect("the earlier endpoint must close")
}

/// Run one command while `reply` answers the recorded control endpoint.
async fn exchange(
    pointer: &Path,
    arguments: &[&str],
    mut reply: impl FnMut(&str, Option<Incarnation>) -> Value,
) -> Outcome {
    exchange_with(pointer, arguments, b"", Ok(()), |method, instance, _| {
        reply(method, instance)
    })
    .await
}

/// As [`exchange`], with standard input, the signature check's result and
/// replies that read the whole request.
async fn exchange_with(
    pointer: &Path,
    arguments: &[&str],
    input: &'static [u8],
    signature: Signature,
    mut reply: impl FnMut(&str, Option<Incarnation>, &Value) -> Value,
) -> Outcome {
    let state = state(pointer);
    prepare_root(&state).unwrap();
    let mut listener = listen(&state).await;
    let pointer = pointer.to_owned();
    let arguments = arguments
        .iter()
        .map(|&text| text.to_owned())
        .collect::<Vec<_>>();
    let mut command = tokio::task::spawn_blocking(move || {
        let arguments = arguments.iter().map(String::as_str).collect::<Vec<_>>();
        execute_with(&pointer, &arguments, input, signature)
    });
    let (mut received, mut bodies) = (Vec::new(), Vec::new());
    let (code, stdout, stderr) = tokio::time::timeout(WAIT, async {
        loop {
            let mut stream = tokio::select! {
                result = &mut command => break result.unwrap(),
                stream = listener.accept() => stream.unwrap(),
            };
            let request: ControlRequest = read_message(&mut stream, WAIT).await.unwrap().unwrap();
            let body = serde_json::to_value(&request.method).unwrap();
            let name = match &body {
                Value::String(name) => name.clone(),
                Value::Object(method) => method.keys().next().unwrap().clone(),
                other => panic!("unexpected method {other}"),
            };
            let answer = reply(&name, request.expected_instance, &body);
            write_message(&mut stream, &answer, WAIT).await.unwrap();
            received.push((name, request.expected_instance));
            bodies.push(body);
        }
    })
    .await
    .expect("the command must finish");
    Outcome {
        code,
        stdout,
        stderr,
        received,
        bodies,
    }
}

fn state(pointer: &Path) -> PathBuf {
    let root = pointer.ancestors().nth(3).unwrap();
    root.join("state")
}

/// Other content of the recorded size in the service executable.
fn change_service_image(program: &Path) {
    std::fs::write(program.join("service/airksvc.exe"), b"SERVICE IMAGE").unwrap();
}

fn instance(text: &str) -> Incarnation {
    text.parse().unwrap()
}

/// A read answers although the service image on disk was replaced, and it does
/// not compare this client with the record.
#[tokio::test]
async fn an_ordinary_read_accepts_a_changed_image_while_the_recorded_service_runs() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    change_service_image(&installed.program);
    let outcome = exchange(&installed.pointer, SEARCH, |method, _| match method {
        "health" => health(VERSION, SERVICE_SHA256),
        "evidence_read" => refused(),
        other => panic!("unexpected request {other}"),
    })
    .await;
    assert_eq!(outcome.error()["code"], "fixture_refusal");
    // Nothing but Health precedes the match, and the read names its instance.
    assert_eq!(
        outcome.received,
        [
            ("health".to_owned(), None),
            ("evidence_read".to_owned(), Some(instance(INSTANCE))),
        ]
    );
}

#[tokio::test]
async fn lifecycle_status_and_doctor_refuse_the_same_changed_image() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    change_service_image(&installed.program);
    let running = |method: &str, _| match method {
        "health" => health(VERSION, SERVICE_SHA256),
        other => panic!("unexpected request {other}"),
    };
    for command in ["start", "stop", "restart"] {
        let outcome = exchange(&installed.pointer, &["service", command], running).await;
        assert_eq!(
            outcome.error()["code"],
            "installation_unverified",
            "{command}"
        );
        assert_ne!(outcome.code, 0, "{command}");
        assert!(
            outcome.received.is_empty(),
            "{command}: {:?}",
            outcome.methods()
        );
    }
    for arguments in [&["service", "status"][..], &["doctor"]] {
        let outcome = exchange(&installed.pointer, arguments, running).await;
        let report = data_of(&outcome.stdout);
        assert_eq!(
            report["installation"]["state"], "unverified",
            "{arguments:?}"
        );
        assert_eq!(report["service"]["state"], "unknown", "{arguments:?}");
        assert!(
            outcome.received.is_empty(),
            "{arguments:?}: {:?}",
            outcome.methods()
        );
    }
}

#[tokio::test]
async fn health_that_differs_from_the_record_is_refused_before_any_other_request() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    for (name, answer, code, exit) in [
        (
            "another service image",
            health(VERSION, CHANGED_SHA256),
            "pair_mismatch",
            4,
        ),
        ("no image", health(VERSION, ""), "pair_mismatch", 4),
        (
            "another version",
            health("0.0.1", SERVICE_SHA256),
            "service_rebind_required",
            4,
        ),
        ("no health", refused(), "fixture_refusal", 1),
    ] {
        let outcome = exchange(&installed.pointer, SEARCH, |_, _| answer.clone()).await;
        assert_eq!(outcome.error()["code"], code, "{name}");
        assert_eq!(outcome.code, exit, "{name}");
        assert_eq!(outcome.received, [("health".to_owned(), None)], "{name}");
    }
}

#[tokio::test]
async fn a_service_replaced_after_the_match_is_refused() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    // The replacement answers as the service does: it compares the instance
    // each request names with its own.
    let outcome = exchange(&installed.pointer, SEARCH, |method, expected| {
        match (method, expected) {
            ("health", None) => health(VERSION, SERVICE_SHA256),
            (_, Some(expected)) if expected != instance(REPLACEMENT) => {
                json!({"status": "failure", "code": "service_instance_changed"})
            }
            _ => panic!("an unfenced {method} reached the replacement"),
        }
    })
    .await;
    assert_eq!(outcome.error()["code"], "service_instance_changed");
    assert_eq!(outcome.methods(), ["health", "evidence_read"]);
}

#[tokio::test]
async fn a_bound_command_cannot_name_a_second_instance() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let state = state(&installed.pointer);
    prepare_root(&state).unwrap();
    let mut listener = Listener::bind(&endpoint(&state, "control").unwrap()).unwrap();
    let pointer = installed.pointer.clone();
    let command = tokio::task::spawn_blocking(move || {
        let crate::install::RecordedDiscovery::Recorded(recorded) =
            crate::install::read_recorded(&pointer)
        else {
            panic!("expected a recorded installation")
        };
        let bound = crate::service::bind(&recorded, VERSION, None).unwrap();
        // The endpoint accepts one connection: a second one would time out.
        crate::service::request_fenced(
            &bound,
            airk_core::service::ControlMethod::HttpEndpoint,
            VERSION,
            Some(instance(REPLACEMENT)),
        )
        .err()
        .unwrap()
        .code
    });
    let mut stream = listener.accept().await.unwrap();
    let request: ControlRequest = read_message(&mut stream, WAIT).await.unwrap().unwrap();
    assert!(matches!(
        request.method,
        airk_core::service::ControlMethod::Health
    ));
    write_message(&mut stream, &health(VERSION, SERVICE_SHA256), WAIT)
        .await
        .unwrap();
    drop(listener);
    assert_eq!(command.await.unwrap(), "service_instance_changed");
}

/// The id of a process that has ended. Its open handle keeps the id from
/// being reused.
fn ended_process() -> (u32, std::os::windows::io::OwnedHandle) {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--list", "--exact", "no such test"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    child.wait().unwrap();
    (child.id(), child.into())
}

fn health_of(service: &str) -> Value {
    let mut health = health(VERSION, SERVICE_SHA256);
    health["observation"]["instance"] = json!(service);
    health["observation"]["policy"]["service"] = json!(service);
    health
}

/// The answers of the instance `current` that the sign-in entry may have
/// started. As the service does, it refuses a request for another instance.
fn sign_in_service(
    current: &str,
    started_by_sign_in: bool,
    process: u32,
    method: &str,
    expected: Option<Incarnation>,
    body: &Value,
) -> Value {
    if expected.is_some_and(|expected| expected != instance(current)) {
        return json!({"status": "failure", "code": "service_instance_changed"});
    }
    match method {
        "health" => health_of(current),
        "login_startup" if started_by_sign_in => {
            json!({"status": "failure", "code": "login_startup_in_use"})
        }
        "login_startup" => json!({"status": "login_startup",
            "login": {"schema": 1, "supported": true, "registered": false}}),
        "keep_running" => {
            json!({"status": "keep_running", "keep_running": true, "needed_by": []})
        }
        "request_epoch" => epoch(),
        "lifecycle" => {
            let mut request = body["lifecycle"].clone();
            request["expected_instance"] = json!(current);
            request["runtime"] = json!("05".repeat(32));
            request["manager"] = json!(false);
            json!({"status": "lifecycle_accepted", "service_instance": current,
                "process_id": process,
                "record": {"id": "06".repeat(32), "request": request, "phase": "draining"}})
        }
        other => panic!("unexpected request {other}"),
    }
}

const TURN_OFF: &[&str] = &["service", "settings", "--login", "off"];

/// The whole command against a service that the sign-in entry started: it
/// restarts that instance, and every later request names the new one.
#[tokio::test]
async fn turning_sign_in_off_continues_with_the_instance_that_the_restart_started() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    let (ended, _handle) = ended_process();
    let mut restarted = false;
    let outcome = exchange_with(
        &installed.pointer,
        TURN_OFF,
        b"",
        Ok(()),
        |method, expected, body| {
            let current = if restarted { REPLACEMENT } else { INSTANCE };
            let answer = sign_in_service(current, !restarted, ended, method, expected, body);
            restarted |= method == "lifecycle";
            answer
        },
    )
    .await;
    assert_eq!(outcome.code, 0, "{} {}", outcome.stdout, outcome.stderr);
    assert_eq!(data_of(&outcome.stdout)["login"]["registered"], false);
    let (first, second) = (Some(instance(INSTANCE)), Some(instance(REPLACEMENT)));
    assert_eq!(
        outcome.received,
        [
            ("health", None),
            ("login_startup", first),
            ("health", None),
            ("request_epoch", first),
            ("lifecycle", first),
            ("health", None),
            ("login_startup", second),
            ("keep_running", second),
        ]
        .map(|(method, expected)| (method.to_owned(), expected))
    );
    assert_eq!(outcome.bodies[4]["lifecycle"]["action"], "restart");
    for request in [1, 6] {
        assert_eq!(
            outcome.bodies[request],
            json!({"login_startup": {"action": "uninstall"}})
        );
    }
}

const THIRD: &str = "33333333333333333333333333333333";

/// Only the instance that refused is stopped, only the one that the restart
/// found is asked again, and it must be the recorded service. Each case ends
/// with a refusal after at most one restart.
#[tokio::test]
async fn turning_sign_in_off_refuses_every_other_instance() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    let (ended, _handle) = ended_process();
    let before = &["health", "login_startup", "health"][..];
    let stopped = &[before, &["request_epoch", "lifecycle", "health"]].concat()[..];
    let asked = &[stopped, &["login_startup"]].concat()[..];
    for (name, instances, methods, code) in [
        (
            // Requests 0 and 1 reach the first instance.
            "replaced before the restart",
            [(2, REPLACEMENT)].as_slice(),
            before,
            "service_instance_changed",
        ),
        (
            "replaced after the restart",
            &[(5, REPLACEMENT), (6, THIRD)],
            asked,
            "service_instance_changed",
        ),
        (
            "another image after the restart",
            &[(5, REPLACEMENT)],
            stopped,
            "pair_mismatch",
        ),
        (
            "started at sign-in again",
            &[(5, REPLACEMENT)],
            asked,
            "login_startup_in_use",
        ),
    ] {
        let mut request = 0;
        let outcome = exchange_with(
            &installed.pointer,
            TURN_OFF,
            b"",
            Ok(()),
            |method, expected, body| {
                let current = instances
                    .iter()
                    .rev()
                    .find(|(from, _)| request >= *from)
                    .map_or(INSTANCE, |(_, instance)| *instance);
                request += 1;
                let mut answer = sign_in_service(current, true, ended, method, expected, body);
                if method == "health" && code == "pair_mismatch" && current != INSTANCE {
                    answer["observation"]["executable_sha256"] = json!(CHANGED_SHA256);
                }
                answer
            },
        )
        .await;
        assert_eq!(outcome.error()["code"], code, "{name}: {}", outcome.stdout);
        assert_ne!(outcome.code, 0, "{name}");
        assert_eq!(outcome.methods(), methods, "{name}");
        if code == "service_instance_changed" {
            assert_eq!(
                outcome.error()["message"],
                "AIRK restarted while you were changing this setting. Run the command again.",
                "{name}"
            );
        }
    }
}

/// `rk open --url` beside a running package: its address and nothing else. No
/// one-time sign-in is asked for, and nothing is started.
#[tokio::test]
async fn a_portable_address_comes_from_the_running_service() {
    use super::manage::{open::OpenCommand, open::portable};
    use clap::Parser;

    let package = airk_ipc::test_support::PrivateTempDir::new().unwrap();
    let control = package.path().join(".airk-portable").join("control");
    std::fs::create_dir(control.parent().unwrap()).unwrap();
    prepare_root(&control).unwrap();
    let mut listener = listen(&control).await;
    let mut command = tokio::task::spawn_blocking({
        let control = control.clone();
        move || {
            let line = ["airk", "open", "diagnostics", "--url"];
            let super::Command::Open(command) = super::Cli::parse_from(line).command else {
                unreachable!()
            };
            let command: OpenCommand = command;
            portable(&control, &command, None, || {
                panic!("an address starts nothing")
            })
            .map(|answer| answer.text)
            .map_err(|failure| failure.error.code)
        }
    });
    let mut received = Vec::new();
    let answer = tokio::time::timeout(WAIT, async {
        loop {
            let mut stream = tokio::select! {
                result = &mut command => break result.unwrap(),
                stream = listener.accept() => stream.unwrap(),
            };
            let request: ControlRequest = read_message(&mut stream, WAIT).await.unwrap().unwrap();
            let method = serde_json::to_value(&request.method).unwrap();
            let answer = match method.as_str() {
                Some("health") => health(VERSION, SERVICE_SHA256),
                Some("http_endpoint") => json!({"status": "http_endpoint", "endpoint": {
                    "schema": 1, "installation": "33".repeat(32),
                    "user": current_user().unwrap(), "namespace": INSTANCE, "generation": 1,
                    "service_instance": INSTANCE, "executable_sha256": SERVICE_SHA256,
                    "url": "http://127.0.0.1:57421/mcp", "state": "ready",
                    "predecessor_digest": null,
                }}),
                _ => json!({"status": "failure", "code": "not_expected"}),
            };
            write_message(&mut stream, &answer, WAIT).await.unwrap();
            received.push(method);
        }
    })
    .await
    .expect("the command must finish");
    assert_eq!(
        answer.as_deref(),
        Ok("http://127.0.0.1:57421/admin/manage/diagnostics")
    );
    assert!(received.contains(&json!("http_endpoint")), "{received:?}");
    assert!(
        received
            .iter()
            .all(|method| method == "health" || method == "http_endpoint"),
        "{received:?}"
    );
}

/// Nothing listens, so a command that needs the service would start it. The
/// full check decides first, and refuses each installation before a start.
#[test]
fn a_stopped_service_takes_the_full_check_before_any_start() {
    let changed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    change_service_image(&changed.program);
    // Both images match their record, but the record names another client.
    let other = managed_windows_fixture(VERSION, OTHER_CLIENT);
    for (name, installed, code) in [
        ("changed service image", &changed, "installation_unverified"),
        ("another client", &other, "pair_mismatch"),
    ] {
        let (exit, stdout, stderr) = execute(&installed.pointer, SEARCH);
        assert_eq!(error_of(&stdout, &stderr)["code"], code, "{name}");
        assert_ne!(exit, 0, "{name}");
        // A start writes its request below the control folder first.
        assert!(!state(&installed.pointer).exists(), "{name}");
    }
}

/// Every command that asks the running service binds it the same way. The
/// list is written by hand from the contract's table.
#[tokio::test]
async fn each_ordinary_command_binds_the_recorded_service_first() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    change_service_image(&installed.program);
    let job = "06".repeat(32);
    for (arguments, requests) in [
        (SEARCH, &["evidence_read"][..]),
        (&["read", "a.md", "--in", "Docs"], &["evidence_read"]),
        (&["folder", "list"], &["catalog_page"]),
        (&["folder", "tree", "--in", "Docs"], &["location_tree"]),
        (&["group", "list"], &["catalog_page"]),
        (&["index", "status", "--in", "Docs"], &["catalog_page"]),
        (&["index", "pause", "--in", "Docs"], &["catalog_page"]),
        (&["job", "list"], &["catalog_page"]),
        (&["job", "show", &job], &["job"]),
        (&["mcp", "access", "list"], &["catalog_page"]),
        (&["service", "settings"], &["login_startup"]),
        (&["service", "logs", "--in", "Docs"], &["catalog_page"]),
    ] {
        let outcome = exchange(&installed.pointer, arguments, |method, _| match method {
            "health" => health(VERSION, SERVICE_SHA256),
            _ => json!({"status": "failure", "code": "fixture_refusal"}),
        })
        .await;
        let (first, later) = outcome.received.split_first().unwrap();
        assert_eq!(first, &("health".to_owned(), None), "{arguments:?}");
        let later_methods = later.iter().map(|(name, _)| &**name).collect::<Vec<_>>();
        assert_eq!(later_methods, requests, "{arguments:?}");
        for (method, expected) in later {
            assert_eq!(
                *expected,
                Some(instance(INSTANCE)),
                "{arguments:?} {method}"
            );
        }
    }
}

/// The everyday read of these tests.
const SEARCH: &[&str] = &["search", "x", "--in", "Docs"];

fn refused() -> Value {
    json!({"status": "failure", "code": "fixture_refusal"})
}

fn catalog_page() -> Value {
    json!({
        "status": "catalog_page",
        "page": {"namespace": "04".repeat(16), "revision": 1, "items": [], "continuation": null},
        "capabilities": {"maximum_registry_schema": 2, "authority_contract": 1,
                         "policy_contract": 1, "production_activation_enabled": true}
    })
}

fn epoch() -> Value {
    json!({"status": "request_epoch", "namespace": "04".repeat(16), "epoch": 1})
}

/// Commands that take the full check, written by hand from the contract's
/// table: arguments, standard input, and whether the refusal names the damage
/// or reports no usable installation. `version`, `service status` and `doctor`
/// report the pair instead.
const FULL: &[(&[&str], &[u8])] = &[
    (&["service", "start"], b""),
    (&["service", "stop"], b""),
    (&["service", "restart"], b""),
    (&["service", "logs"], b""),
    (
        &["folder", "add", ".", "--name", "Fixture", "--preview"],
        b"",
    ),
    (&["open"], b""),
    (&["open", "admin", "--url"], b""),
    (&["help", "search", "--web"], b""),
];

/// The private service commands that take the full check. They keep their bare
/// documents, so they are not run with `--json`.
const PRIVATE_FULL: &[(&[&str], &[u8])] = &[
    (&["service", "setup-receipt"], b""),
    (
        &["service", "record-error", "--operation", "search"],
        br#"{"code":"fixture","detail":"fixture"}"#,
    ),
    (&["service", "uninstall", "--yes"], b""),
];

#[tokio::test]
async fn every_full_check_command_refuses_a_damaged_pair_without_a_request() {
    // A changed service image, then a pair whose signature does not verify.
    for (damage, changed, signature, code) in [
        ("image", true, Ok(()), "installation_unverified"),
        ("signature", false, bad_signature(), "signature_unverified"),
    ] {
        let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
        if changed {
            change_service_image(&installed.program);
        }
        for &(arguments, input) in FULL {
            let outcome = exchange_with(
                &installed.pointer,
                arguments,
                input,
                signature.clone(),
                |method, _, _| panic!("{arguments:?} sent {method}"),
            )
            .await;
            assert_eq!(outcome.error()["code"], code, "{damage} {arguments:?}");
            assert_ne!(outcome.code, 0, "{damage} {arguments:?}");
            assert!(outcome.received.is_empty(), "{damage} {arguments:?}");
        }
        for &(arguments, input) in PRIVATE_FULL {
            let outcome = exchange_with(
                &installed.pointer,
                &[&["--output", "json"], arguments].concat(),
                input,
                signature.clone(),
                |method, _, _| panic!("{arguments:?} sent {method}"),
            )
            .await;
            assert_eq!(outcome.error()["code"], code, "{damage} {arguments:?}");
            assert_ne!(outcome.code, 0, "{damage} {arguments:?}");
            assert!(outcome.received.is_empty(), "{damage} {arguments:?}");
        }
        for arguments in [&["version"][..], &["service", "status"], &["doctor"]] {
            let outcome = exchange_with(
                &installed.pointer,
                arguments,
                b"",
                signature.clone(),
                |method, _, _| panic!("{arguments:?} sent {method}"),
            )
            .await;
            let report = data_of(&outcome.stdout);
            assert_eq!(
                report["installation"]["state"], "unverified",
                "{damage} {arguments:?}"
            );
            assert!(outcome.received.is_empty(), "{damage} {arguments:?}");
        }
        // Removal stopped at the check: it saved no operation and no owner.
        let saved = std::fs::read_dir(installed.pointer.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert_eq!(saved, ["current.json"], "{damage}");
        // An ordinary read makes neither check, so it still asks the service.
        let outcome = exchange_with(
            &installed.pointer,
            SEARCH,
            b"",
            signature,
            |method, _, _| match method {
                "health" => health(VERSION, SERVICE_SHA256),
                _ => refused(),
            },
        )
        .await;
        assert_eq!(outcome.methods(), ["health", "evidence_read"], "{damage}");
    }
}

fn registration() -> Value {
    json!({"binding": "05".repeat(32), "root": "/source", "data_root": "/data",
           "collection": "fixture"})
}

const INDEX: &str = "idx_07070707070707070707070707070707";

/// A complete answer to each request of the commands below. The library holds
/// one folder, `Fixture`, with one source root.
fn completed(method: &str, body: &Value) -> Value {
    match method {
        "health" => health(VERSION, SERVICE_SHA256),
        "lifecycle_status" => {
            json!({"status": "lifecycle_status", "explicitly_stopped": false, "pending": null})
        }
        "storage_inventory" => json!({"status": "storage_inventory",
            "inventory": {"schema": 1, "locations": [], "not_covered": []}}),
        "catalog_page" => {
            let mut answer = catalog_page();
            answer["page"]["items"] = match body["catalog_page"]["request"]["kind"].as_str() {
                Some("indexes") => json!([{"kind": "index", "value": {
                    "id": INDEX, "name": "Fixture", "backing": registration(),
                    "definition_revision": 1, "source_revision": 1, "policy": null,
                    "tombstone": false, "source_import": "complete"}}]),
                Some("sources") => json!([{"kind": "source", "value": {
                    "id": format!("src_{}", "08".repeat(16)), "index_id": INDEX,
                    "canonical_path": "/source", "owner": true, "enabled": true, "aliases": []}}]),
                Some(_) => json!([]),
                None => panic!("a catalog page names its kind: {body}"),
            };
            answer
        }
        "request_epoch" => epoch(),
        "client_request_prepare" => json!({"status": "client_request_prepared",
            "nonce": body["client_request_prepare"]["key"]["nonce"],
            "project": "05".repeat(32), "kind": "index", "duplicate": false}),
        "client_request_submit" => json!({"status": "job", "job": {
            "id": "06".repeat(32), "project": "05".repeat(32), "kind": "index",
            "state": "running", "fencing_generation": 1, "attempts": 1, "outcome": null}}),
        "client_request_forget" => json!({"status": "client_request_forgotten",
            "nonce": "09".repeat(16), "existed": true}),
        _ => refused(),
    }
}

/// The requests of one command, each after the first fenced to the instance
/// that answered first.
fn fenced(steps: &[&str]) -> Vec<(String, Option<Incarnation>)> {
    steps
        .iter()
        .enumerate()
        .map(|(step, &method)| {
            let bound = (step > 0).then(|| instance(INSTANCE));
            (method.to_owned(), bound)
        })
        .collect()
}

/// A command that sends several requests keeps the instance of its first
/// answer. The service is replaced by another instance of the same image
/// between any two steps: every later request still names the first instance,
/// and the command reports the change.
#[tokio::test]
async fn each_sequence_keeps_its_first_instance() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    let control = state(&installed.pointer).to_str().unwrap().to_owned();
    let chosen = installed.program.parent().unwrap().join("chosen");
    let chosen = chosen.to_str().unwrap();
    let diagnosis = [
        "health",
        "lifecycle_status",
        "storage_inventory",
        "catalog_page",
        "catalog_page",
        "catalog_page",
        "index_status",
    ];
    for (arguments, steps, code) in [
        (
            vec!["index", "refresh", "--in", "Fixture"],
            &[
                "health",
                "catalog_page",
                "catalog_page",
                "catalog_page",
                "request_epoch",
                "client_request_prepare",
                "client_request_submit",
                "client_request_forget",
            ][..],
            0,
        ),
        (
            vec!["group", "create", "New", "--member", "Fixture", "--preview"],
            &[
                "health",
                "catalog_page",
                "catalog_page",
                "catalog_page",
                "request_epoch",
                "catalog_page",
                "catalog_preview",
            ],
            1,
        ),
        (
            vec![
                "folder",
                "add",
                chosen,
                "--name",
                "New",
                "--storage",
                chosen,
                "--preview",
            ],
            &[
                "health",
                "catalog_page",
                "request_epoch",
                "catalog_index_setup_draft",
            ],
            1,
        ),
        (vec!["doctor", "--in", "Fixture"], &diagnosis, 1),
        (
            vec![
                "doctor",
                "--in",
                "Fixture",
                "--service-runtime-dir",
                &control,
            ],
            &diagnosis,
            1,
        ),
    ] {
        let expected = fenced(steps);
        let outcome = exchange_with(
            &installed.pointer,
            &arguments,
            b"",
            Ok(()),
            |method, _, body| completed(method, body),
        )
        .await;
        assert_eq!(outcome.received, expected, "{arguments:?}");
        assert_eq!(outcome.code, code, "{arguments:?}: {}", outcome.stdout);
        // `answered` requests reach the first instance, then the other one.
        for (answered, &next) in steps.iter().enumerate().skip(1) {
            let mut sent = 0;
            let outcome = exchange_with(
                &installed.pointer,
                &arguments,
                b"",
                Ok(()),
                |method, expected, body| {
                    sent += 1;
                    if sent <= answered {
                        return completed(method, body);
                    }
                    if expected.is_some_and(|expected| expected != instance(REPLACEMENT)) {
                        return json!({"status": "failure", "code": "service_instance_changed"});
                    }
                    let mut answer = completed(method, body);
                    if method == "health" {
                        answer["observation"]["instance"] = json!(REPLACEMENT);
                    }
                    answer
                },
            )
            .await;
            let name = format!("{arguments:?} after {answered}");
            let sent = outcome.received.len();
            assert!(sent > answered && sent <= expected.len(), "{name}");
            assert_eq!(outcome.received, expected[..sent], "{name}");
            // Only the cleanup of a finished request may fail quietly.
            if next == "client_request_forget" {
                assert_eq!(outcome.code, 0, "{name}");
                continue;
            }
            assert_eq!(
                outcome.error()["code"],
                "service_instance_changed",
                "{name}"
            );
            assert_ne!(outcome.code, 0, "{name}");
        }
    }
}

/// Damaged metadata is refused by the lighter check too, before any request.
#[tokio::test]
async fn a_changed_record_is_refused_without_a_request() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let path = installed.program.join("install-record.json");
    let mut record = std::fs::read(&path).unwrap();
    record.push(b' ');
    std::fs::write(&path, record).unwrap();
    for (arguments, code) in [
        (SEARCH, "installation_not_found"),
        (&["folder", "list"], "install_record_digest_mismatch"),
        (&["job", "list"], "install_record_digest_mismatch"),
        (&["service", "settings"], "install_record_digest_mismatch"),
    ] {
        let outcome = exchange(&installed.pointer, arguments, |method, _| {
            panic!("{arguments:?} sent {method}")
        })
        .await;
        assert_eq!(outcome.error()["code"], code, "{arguments:?}");
        assert_ne!(outcome.code, 0, "{arguments:?}");
        assert!(outcome.received.is_empty(), "{arguments:?}");
    }
}

/// A new folder in the default storage takes that folder and the service from
/// one full check. With its own storage it is an ordinary request.
#[tokio::test]
async fn a_new_folder_takes_storage_and_service_from_one_check() {
    let steps = fenced(&[
        "health",
        "catalog_page",
        "request_epoch",
        "catalog_index_setup_draft",
    ]);
    let installed = managed_windows_fixture(VERSION, &this_client());
    let root = installed.program.parent().unwrap().to_owned();
    let default = root.join("data").to_str().unwrap().to_owned();
    let chosen = root.join("chosen").to_str().unwrap().to_owned();
    let add = ["folder", "add", &*chosen, "--name", "Fixture", "--preview"];
    let run = async |arguments: Vec<&str>| {
        exchange_with(
            &installed.pointer,
            &arguments,
            b"",
            Ok(()),
            |method, _, body| completed(method, body),
        )
        .await
    };
    let outcome = run(add.to_vec()).await;
    assert_eq!(outcome.received, steps);
    let draft = &outcome.bodies[3]["catalog_index_setup_draft"]["selection"];
    assert_eq!(draft["data_root"], default.as_str());
    assert_eq!(draft["setup_watch"], true);
    // The list of full checks covers the default storage of a damaged pair.
    change_service_image(&installed.program);
    let outcome = run([&add[..], &["--storage", &chosen]].concat()).await;
    assert_eq!(outcome.received, steps);
    let draft = &outcome.bodies[3]["catalog_index_setup_draft"]["selection"];
    assert_eq!(draft["data_root"], chosen.as_str());
}

/// `--service-runtime-dir` selects an endpoint no record describes. It stays
/// unbound and borrows nothing from the installation, not even its storage.
#[tokio::test]
async fn an_explicit_control_folder_reads_no_installation() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    change_service_image(&installed.program);
    let control = state(&installed.pointer).to_str().unwrap().to_owned();
    let explicit = ["--service-runtime-dir", &*control];
    // An endpoint of another image: no record is compared with it.
    let reply = |method: &str, _: Option<Incarnation>| match method {
        "health" => health(VERSION, CHANGED_SHA256),
        _ => refused(),
    };
    for (command, method) in [
        (SEARCH, "evidence_read"),
        (&["folder", "list"], "catalog_page"),
    ] {
        let outcome = exchange(&installed.pointer, &[command, &explicit].concat(), reply).await;
        assert_eq!(
            outcome.received,
            [("health".to_owned(), None), (method.to_owned(), None)]
        );
        assert_eq!(outcome.error()["code"], "fixture_refusal");
    }
    let outcome = exchange(
        &installed.pointer,
        &[
            &["folder", "add", ".", "--name", "Fixture", "--preview"][..],
            &explicit,
        ]
        .concat(),
        |method, _| panic!("sent {method}"),
    )
    .await;
    assert_eq!(outcome.code, 2);
    assert!(
        outcome.error()["message"]
            .as_str()
            .unwrap()
            .contains("--storage")
    );
}

fn recorded_at(pointer: &Path) -> crate::install::Recorded {
    match crate::install::read_recorded(pointer) {
        crate::install::RecordedDiscovery::Recorded(recorded) => *recorded,
        other => panic!("expected a recorded installation, got {other:?}"),
    }
}

fn started(answer: Value) -> crate::start::Started {
    crate::start::Started {
        health: serde_json::from_value(answer).unwrap(),
        started: true,
        starter_job_may_stop_service: false,
    }
}

/// Nothing listens: the service is started once, in the automatic mode, and
/// the command binds the instance that start reported.
#[test]
fn an_absent_service_is_started_automatically_and_bound() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    let recorded = recorded_at(&installed.pointer);
    let image = installed.program.join("service/airksvc.exe");
    let mut starts = 0;
    let control = with_fixture_pointer(&installed.pointer, Ok(()), || {
        super::admit_recorded(&recorded, |found, mode| {
            starts += 1;
            assert_eq!(found.airk, image);
            assert_eq!(mode, airk_core::install_record::StartMode::Automatic);
            Ok(started(health(VERSION, SERVICE_SHA256)))
        })
    })
    .unwrap();
    assert_eq!(starts, 1);
    assert_eq!(control.instance(), Some(instance(INSTANCE)));
}

/// The command read one installation and the pointer now names another.
#[test]
fn a_pointer_published_before_the_full_check_is_refused_without_a_start() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let next = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let recorded = recorded_at(&installed.pointer);
    std::fs::write(&installed.pointer, std::fs::read(&next.pointer).unwrap()).unwrap();
    let line = with_fixture_pointer(&installed.pointer, Ok(()), || {
        super::admit_recorded(&recorded, |_, _| panic!("the other installation started"))
    })
    .unwrap_err();
    assert_eq!(line.code, "pair_mismatch");
    assert_eq!(
        line.message,
        "The AIRK installation changed while this command ran. Run the command again."
    );
}

/// The answer after a start is compared with the record like any other.
#[test]
fn a_started_service_that_differs_from_the_record_is_refused() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    let recorded = recorded_at(&installed.pointer);
    for (name, answer, code) in [
        (
            "another service image",
            health(VERSION, CHANGED_SHA256),
            "pair_mismatch",
        ),
        (
            "another version",
            health("0.0.1", SERVICE_SHA256),
            "pair_mismatch",
        ),
        ("no health", refused(), "fixture_refusal"),
    ] {
        let line = with_fixture_pointer(&installed.pointer, Ok(()), || {
            super::admit_recorded(&recorded, |_, _| Ok(started(answer)))
        })
        .unwrap_err();
        assert_eq!(line.code, code, "{name}");
    }
}

/// A saved explicit Stop is not a service that is simply absent. The automatic
/// start is asked for in that mode, the start path refuses it, and the command
/// reports that refusal unchanged.
#[test]
fn a_refused_automatic_start_is_reported_unchanged() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    let recorded = recorded_at(&installed.pointer);
    let refusal = crate::contract::ErrorLine::new(
        crate::contract::ExitClass::Refused,
        "fixture_stop_saved",
        false,
        "if it was stopped explicitly, run `airk service start`",
    );
    let line = with_fixture_pointer(&installed.pointer, Ok(()), || {
        super::admit_recorded(&recorded, |_, mode| {
            assert_eq!(mode, airk_core::install_record::StartMode::Automatic);
            Err(refusal.clone())
        })
    })
    .unwrap_err();
    assert_eq!(line.code, "fixture_stop_saved");
    assert_eq!(line.message, refusal.message);
}

/// The full check before a start includes the signatures.
#[test]
fn a_stopped_service_with_an_unverified_signature_is_not_started() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let (exit, stdout, stderr) = execute_with(&installed.pointer, SEARCH, b"", bad_signature());
    assert_eq!(error_of(&stdout, &stderr)["code"], "signature_unverified");
    assert_eq!(exit, 7);
    assert!(!state(&installed.pointer).exists());
}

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

impl Outcome {
    fn error(&self) -> Value {
        serde_json::from_str(&self.stderr)
            .unwrap_or_else(|_| panic!("expected one error line: {}", self.stderr))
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
        window: None,
    };
    let line = ["airk", "--output", "json"]
        .iter()
        .chain(arguments)
        .map(OsString::from)
        .collect();
    let code = with_fixture_pointer(pointer, signature, || run(line, &mut io));
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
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
    let mut listener = Listener::bind(&endpoint(&state, "control").unwrap()).unwrap();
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

#[tokio::test]
async fn an_ordinary_read_accepts_a_changed_image_while_the_recorded_service_runs() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    change_service_image(&installed.program);
    let outcome = exchange(
        &installed.pointer,
        &["tools", "list"],
        |method, _| match method {
            "health" => health(VERSION, SERVICE_SHA256),
            "tools_catalog" => json!({"status": "tools_catalog", "document": "{\"tools\":[]}"}),
            other => panic!("unexpected request {other}"),
        },
    )
    .await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "{\"tools\":[]}\n");
    // Nothing but Health precedes the match, and the read names its instance.
    assert_eq!(
        outcome.received,
        [
            ("health".to_owned(), None),
            ("tools_catalog".to_owned(), Some(instance(INSTANCE))),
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
        let report: Value = serde_json::from_str(&outcome.stdout).unwrap();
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
    let refused = json!({"status": "failure", "code": "fixture_refusal"});
    for (name, answer, code, class) in [
        (
            "another service image",
            health(VERSION, CHANGED_SHA256),
            "pair_mismatch",
            "incompatible_pair",
        ),
        (
            "no image",
            health(VERSION, ""),
            "pair_mismatch",
            "incompatible_pair",
        ),
        (
            "another version",
            health("0.0.1", SERVICE_SHA256),
            "service_rebind_required",
            "incompatible_pair",
        ),
        ("no health", refused, "fixture_refusal", "refused"),
    ] {
        let outcome = exchange(&installed.pointer, &["tools", "list"], |_, _| {
            answer.clone()
        })
        .await;
        assert_eq!(outcome.error()["code"], code, "{name}");
        assert_eq!(outcome.error()["class"], class, "{name}");
        assert_ne!(outcome.code, 0, "{name}");
        assert!(outcome.stdout.is_empty(), "{name}");
        assert_eq!(outcome.received, [("health".to_owned(), None)], "{name}");
    }
}

#[tokio::test]
async fn a_service_replaced_after_the_match_is_refused() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    // The replacement answers as the service does: it compares the instance
    // each request names with its own.
    let outcome = exchange(
        &installed.pointer,
        &["tools", "list"],
        |method, expected| match (method, expected) {
            ("health", None) => health(VERSION, SERVICE_SHA256),
            (_, Some(expected)) if expected != instance(REPLACEMENT) => {
                json!({"status": "failure", "code": "service_instance_changed"})
            }
            _ => panic!("an unfenced {method} reached the replacement"),
        },
    )
    .await;
    assert_eq!(outcome.error()["code"], "service_instance_changed");
    assert!(outcome.stdout.is_empty());
    assert_eq!(outcome.methods(), ["health", "tools_catalog"]);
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
        let bound = crate::service::bind(&recorded, VERSION).unwrap();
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
        let (exit, stdout, stderr) = execute(&installed.pointer, &["tools", "list"]);
        let error: Value = serde_json::from_str(&stderr).unwrap();
        assert_eq!(error["code"], code, "{name}");
        assert_ne!(exit, 0, "{name}");
        assert!(stdout.is_empty(), "{name}");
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
    let project = "05".repeat(32);
    let job = "06".repeat(32);
    for (arguments, requests) in [
        (&["tools", "list"][..], &["tools_catalog"][..]),
        (&["tools", "call", "help"], &["tools_call"]),
        (&["jobs", "get", &job], &["job"]),
        (&["projects"], &["projects"]),
        (&["scope", "defaults"], &["workspace_scope_defaults"]),
        (&["service", "health"], &["health"]),
        (&["service", "inventory"], &["storage_inventory"]),
        (&["library", "list"], &["catalog_page"]),
        (&["settings", "show"], &["agent_settings"]),
        (
            &["settings", "child-limit", "4", "--expected-revision", "r1"],
            &["agent_settings_apply_owner"],
        ),
        (
            &["--service-project", &project, "progress"],
            &["resolve_project"],
        ),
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

const BINDING: &str = "0505050505050505050505050505050505050505050505050505050505050505";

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

fn resolved() -> Value {
    json!({"status": "resolved", "registration": {
        "binding": BINDING, "root": "/source", "data_root": "/data", "collection": "fixture"}})
}

const SET_CAPTURE: &[&str] = &[
    "records",
    "settings",
    "set",
    "conversation",
    "--expected-revision",
    "r1",
    "--capture",
    "outline",
];
const SET_DISCLOSURE: &[&str] = &["records", "settings", "disclosure", "--full-text", "false"];
const APPLY_CAPTURE: &[u8] = br#"{"expected_revision":"r1","changes":[{"key":"workbench.records.conversation.capture","value":"full_text"}]}"#;
const RAW_REGISTER: &[u8] = br#"{"register":{"project":{"binding":"0505050505050505050505050505050505050505050505050505050505050505","root":"/source","data_root":"/data","collection":"fixture"}}}"#;

/// Commands that take the full check, written by hand from the contract's
/// table: arguments, standard input, and whether the refusal names the damage
/// or reports no usable installation. `version`, `service status` and `doctor`
/// report the pair instead.
const FULL: &[(&[&str], &[u8], bool)] = &[
    (&["service", "start"], b"", true),
    (&["service", "stop"], b"", true),
    (&["service", "restart"], b"", true),
    (&["service", "shutdown"], b"", false),
    (&["service", "setup-receipt"], b"", true),
    (&["service", "login", "status"], b"", true),
    (
        &["service", "record-error", "--operation", "search"],
        br#"{"code":"fixture","detail":"fixture"}"#,
        true,
    ),
    (&["service", "uninstall", "--yes"], b"", true),
    (&["service", "rpc", "--stdin"], br#""shutdown""#, true),
    (&["service", "rpc", "--stdin"], RAW_REGISTER, true),
    (&["service", "rpc", "--stdin"], br#""health""#, true),
    (SET_CAPTURE, b"", false),
    (SET_DISCLOSURE, b"", false),
    (&["records", "owner"], b"{}", false),
    (&["settings", "apply"], APPLY_CAPTURE, false),
    (&["library", "setup", "--name", "Fixture"], b"", true),
    (&["folder", "add", ".", "--name", "Fixture"], b"", true),
    (&["init"], b"", true),
    (&["service", "requests", "list"], b"", true),
    (&["service", "requests", "retry", NONCE], b"", true),
];

const NONCE: &str = "09090909090909090909090909090909";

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
        for &(arguments, input, named) in FULL {
            let outcome = exchange_with(
                &installed.pointer,
                arguments,
                input,
                signature.clone(),
                |method, _, _| panic!("{arguments:?} sent {method}"),
            )
            .await;
            let expected = if named {
                code
            } else {
                "installation_not_found"
            };
            assert_eq!(outcome.error()["code"], expected, "{damage} {arguments:?}");
            assert_ne!(outcome.code, 0, "{damage} {arguments:?}");
            assert!(outcome.stdout.is_empty(), "{damage} {arguments:?}");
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
            let report: Value = serde_json::from_str(&outcome.stdout).unwrap();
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
            &["tools", "list"],
            b"",
            signature,
            |method, _, _| match method {
                "health" => health(VERSION, SERVICE_SHA256),
                _ => refused(),
            },
        )
        .await;
        assert_eq!(outcome.methods(), ["health", "tools_catalog"], "{damage}");
    }
}

/// With an intact pair the same commands send `Health` first and fence the
/// request that follows to the instance it named.
#[tokio::test]
async fn full_check_requests_name_the_instance_that_answered_health() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    for (arguments, input, request) in [
        (&["service", "shutdown"][..], &b""[..], "shutdown"),
        (&["service", "rpc", "--stdin"], br#""shutdown""#, "shutdown"),
        (&["service", "rpc", "--stdin"], RAW_REGISTER, "register"),
        (SET_CAPTURE, b"", "agent_settings_apply_owner"),
        (SET_DISCLOSURE, b"", "workbench_record_disclosure"),
        (
            &["settings", "apply"],
            APPLY_CAPTURE,
            "agent_settings_apply_owner",
        ),
    ] {
        let outcome = exchange_with(
            &installed.pointer,
            arguments,
            input,
            Ok(()),
            |method, _, _| match method {
                "health" => health(VERSION, SERVICE_SHA256),
                _ => refused(),
            },
        )
        .await;
        assert_eq!(
            outcome.received,
            [
                ("health".to_owned(), None),
                (request.to_owned(), Some(instance(INSTANCE))),
            ],
            "{arguments:?}"
        );
    }
}

/// A complete answer to each request of the commands below.
fn completed(method: &str, body: &Value) -> Value {
    let registration = &resolved()["registration"];
    match method {
        "health" => {
            let mut answer = health(VERSION, SERVICE_SHA256);
            answer["observation"]["catalog_clock"] =
                json!({"namespace": "04".repeat(16), "revision": 1});
            answer
        }
        "plan_registration" => {
            json!({"status": "registration_plan", "registration": registration})
        }
        "reserve_project" => json!({"status": "registered", "project": {
            "registration": registration, "fencing_generation": 1, "paused": false}}),
        "prepare_storage" => json!({"status": "storage_prepared", "registration": registration}),
        "lifecycle_status" => {
            json!({"status": "lifecycle_status", "explicitly_stopped": false, "pending": null})
        }
        "catalog_page" => {
            let mut answer = catalog_page();
            answer["page"]["items"] = json!([{"kind": "index", "value": {
                "id": format!("idx_{}", "07".repeat(16)), "name": "Fixture", "backing": registration,
                "definition_revision": 1, "source_revision": 1, "policy": null,
                "tombstone": false, "source_import": "complete"}}]);
            answer
        }
        "prepare_configuration" => json!({"status": "configuration_prepared", "request": {
            "incarnation": "03".repeat(16), "settings": "02".repeat(32),
            "configuration": {"operation": "clear_usage"}}}),
        "request_epoch" => epoch(),
        "client_request_prepare" => json!({"status": "client_request_prepared",
            "nonce": body["client_request_prepare"]["key"]["nonce"],
            "project": BINDING, "kind": "inspect", "duplicate": false}),
        "client_request_submit" => json!({"status": "job", "job": {
            "id": "06".repeat(32), "project": BINDING, "kind": "inspect", "state": "running",
            "fencing_generation": 1, "attempts": 1, "outcome": null}}),
        "client_request_forget" => {
            json!({"status": "client_request_forgotten", "nonce": NONCE, "existed": true})
        }
        "client_request_list" => {
            json!({"status": "client_requests", "pending": [], "capacity": 16})
        }
        // Only the order and the fence of the last index read matter here.
        "tools_call" => refused(),
        other => panic!("unexpected request {other}"),
    }
}

/// Full-check commands that send several requests keep the instance of their
/// first answer. The service is replaced by another instance of the same image
/// between any two steps: the next request still names the first instance, the
/// command reports the change and sends nothing more.
#[tokio::test]
async fn each_full_check_sequence_keeps_its_first_instance() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    let control = state(&installed.pointer).to_str().unwrap().to_owned();
    let draft = installed.program.parent().unwrap().join("draft.json");
    std::fs::write(&draft, br#"{"operation":"clear_usage"}"#).unwrap();
    let draft = draft.to_str().unwrap();
    let diagnosis = [
        "health",
        "lifecycle_status",
        "health",
        "catalog_page",
        "tools_call",
    ];
    let requests = ["--service-project", BINDING, "service", "requests"];
    for (arguments, steps, code) in [
        (
            vec!["init"],
            &[
                "health",
                "plan_registration",
                "reserve_project",
                "prepare_storage",
            ][..],
            0,
        ),
        (vec!["doctor", "--index", "Fixture"], &diagnosis, 1),
        (
            vec![
                "--service-runtime-dir",
                &control,
                "doctor",
                "--index",
                "Fixture",
            ],
            &diagnosis,
            1,
        ),
        (
            vec!["service", "requests", "retry", NONCE],
            &["health", "client_request_submit", "client_request_forget"],
            0,
        ),
        (
            vec!["service", "requests", "list"],
            &["health", "client_request_list"],
            0,
        ),
        (
            [&requests[..], &["prepare", "--kind", "inspect"]].concat(),
            &["health", "request_epoch", "client_request_prepare"],
            0,
        ),
        (
            [&requests[..], &["prepare-configuration", "--file", draft]].concat(),
            &[
                "health",
                "prepare_configuration",
                "request_epoch",
                "client_request_prepare",
            ],
            0,
        ),
    ] {
        let bound = Some(instance(INSTANCE));
        let fenced = steps
            .iter()
            .enumerate()
            .map(|(step, &method)| (method.to_owned(), bound.filter(|_| step > 0)))
            .collect::<Vec<_>>();
        let outcome = exchange_with(
            &installed.pointer,
            &arguments,
            b"",
            Ok(()),
            |method, _, body| completed(method, body),
        )
        .await;
        assert_eq!(outcome.received, fenced, "{arguments:?}");
        assert_eq!(outcome.code, code, "{arguments:?}: {}", outcome.stderr);
        // `answered` requests reach the first instance, then the other one.
        for answered in 1..steps.len() {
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
            assert_eq!(outcome.received, fenced[..=answered], "{name}");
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
        (&["tools", "list"][..], "installation_not_found"),
        (&["service", "health"], "installation_not_found"),
        (&["index", "status"], "installation_not_found"),
        (&["projects"], "install_record_digest_mismatch"),
        (&["service", "inventory"], "install_record_digest_mismatch"),
        (&["library", "list"], "install_record_digest_mismatch"),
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

/// The service has no catalog, so the read falls back to a second route. By
/// then another instance of the same image answers. The command must keep the
/// instance it bound: it neither asks for a new one nor accepts one.
#[tokio::test]
async fn a_fallback_keeps_the_first_bound_instance() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let bound = Some(instance(INSTANCE));
    for (arguments, fallback) in [
        (
            &["tools", "call", "airk_search", "--args", r#"{"query":"x"}"#][..],
            "resolve_project",
        ),
        (&["index", "status"], "health"),
    ] {
        let mut sent = 0;
        let outcome = exchange(&installed.pointer, arguments, |method, expected| {
            sent += 1;
            match (sent, method, expected) {
                // The first instance. Its Health names no catalog.
                (1, "health", None) => health(VERSION, SERVICE_SHA256),
                (2, "health", expected) if expected == bound => health(VERSION, SERVICE_SHA256),
                // The replacement reports the same version and image.
                (_, "health", None) => {
                    let mut other = health(VERSION, SERVICE_SHA256);
                    other["observation"]["instance"] = json!(REPLACEMENT);
                    other
                }
                (_, _, Some(expected)) if expected != instance(REPLACEMENT) => {
                    json!({"status": "failure", "code": "service_instance_changed"})
                }
                _ => refused(),
            }
        })
        .await;
        assert_eq!(
            outcome.received,
            [
                ("health".to_owned(), None),
                ("health".to_owned(), bound),
                (fallback.to_owned(), bound),
            ],
            "{arguments:?}"
        );
        assert_eq!(
            outcome.error()["code"],
            "service_instance_changed",
            "{arguments:?}"
        );
        assert!(outcome.stdout.is_empty(), "{arguments:?}");
    }
}

/// Every step of a keyed job names the instance bound before the first.
#[tokio::test]
async fn a_job_names_one_instance_in_every_step() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let job = "06".repeat(32);
    let mut nonce = Value::Null;
    let outcome = exchange_with(
        &installed.pointer,
        &["--service-project", BINDING, "inspect"],
        b"",
        Ok(()),
        |method, _, body| match method {
            "health" => health(VERSION, SERVICE_SHA256),
            "resolve_project" => resolved(),
            "request_epoch" => epoch(),
            "client_request_prepare" => {
                nonce = body["client_request_prepare"]["key"]["nonce"].clone();
                json!({"status": "client_request_prepared", "nonce": nonce,
                       "project": BINDING, "kind": "inspect", "duplicate": false})
            }
            "client_request_submit" => {
                json!({"status": "job", "job": {"id": job, "project": BINDING,
                       "kind": "inspect", "state": "running", "fencing_generation": 1,
                       "attempts": 1, "outcome": null}})
            }
            "client_request_forget" => {
                json!({"status": "client_request_forgotten", "nonce": nonce, "existed": true})
            }
            other => panic!("unexpected request {other}"),
        },
    )
    .await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let bound = Some(instance(INSTANCE));
    assert_eq!(
        outcome.received,
        [
            ("health".to_owned(), None),
            ("resolve_project".to_owned(), bound),
            ("request_epoch".to_owned(), bound),
            ("client_request_prepare".to_owned(), bound),
            ("client_request_submit".to_owned(), bound),
            ("client_request_forget".to_owned(), bound),
        ]
    );
}

/// A catalog change reads, reviews and previews against one instance.
#[tokio::test]
async fn a_library_change_names_one_instance_in_every_step() {
    let installed = managed_windows_fixture(VERSION, &this_client());
    change_service_image(&installed.program);
    let outcome = exchange(
        &installed.pointer,
        &["library", "set-create", "--name", "Fixture"],
        |method, _| match method {
            "health" => health(VERSION, SERVICE_SHA256),
            "catalog_page" => catalog_page(),
            "request_epoch" => epoch(),
            _ => refused(),
        },
    )
    .await;
    let bound = Some(instance(INSTANCE));
    assert_eq!(
        outcome.received,
        [
            ("health".to_owned(), None),
            ("catalog_page".to_owned(), bound),
            ("request_epoch".to_owned(), bound),
            ("catalog_preview".to_owned(), bound),
        ]
    );
}

/// A draft in the default storage takes that folder and the service from one
/// full check. With its own storage it is an ordinary request.
#[tokio::test]
async fn a_library_draft_takes_storage_and_service_from_one_check() {
    let reply = |method: &str, _: Option<Incarnation>| match method {
        "health" => health(VERSION, SERVICE_SHA256),
        "catalog_page" => catalog_page(),
        "request_epoch" => epoch(),
        _ => refused(),
    };
    let bound = Some(instance(INSTANCE));
    let steps = [
        ("health".to_owned(), None),
        ("catalog_page".to_owned(), bound),
        ("request_epoch".to_owned(), bound),
        ("catalog_index_setup_draft".to_owned(), bound),
    ];
    let installed = managed_windows_fixture(VERSION, &this_client());
    let root = installed.program.parent().unwrap().to_owned();
    let default = root.join("data").to_str().unwrap().to_owned();
    let chosen = root.join("chosen").to_str().unwrap().to_owned();
    let setup = ["library", "setup", "--name", "Fixture"];
    let outcome = exchange(&installed.pointer, &setup, reply).await;
    assert_eq!(outcome.received, steps);
    let draft = &outcome.bodies[3]["catalog_index_setup_draft"]["selection"];
    assert_eq!(draft["data_root"], default.as_str());
    // The list of full checks covers the default storage of a damaged pair.
    change_service_image(&installed.program);
    let setup = [&["--data-dir", &*chosen][..], &setup].concat();
    let outcome = exchange(&installed.pointer, &setup, reply).await;
    assert_eq!(outcome.received, steps);
    let draft = &outcome.bodies[3]["catalog_index_setup_draft"]["selection"];
    assert_eq!(draft["data_root"], chosen.as_str());
}

/// `--service-runtime-dir` selects an endpoint no record describes. It stays
/// unbound, and only borrowing the installation's data folder reads the pair.
#[tokio::test]
async fn an_explicit_control_folder_borrows_default_storage_only_from_a_full_check() {
    let installed = managed_windows_fixture(VERSION, OTHER_CLIENT);
    let control = state(&installed.pointer).to_str().unwrap().to_owned();
    let root = installed.program.parent().unwrap().to_owned();
    let default = root.join("data").to_str().unwrap().to_owned();
    let chosen = root.join("chosen").to_str().unwrap().to_owned();
    let reply = |method: &str, _: Option<Incarnation>| match method {
        // An endpoint of another image: no record is compared with it.
        "health" => health(VERSION, CHANGED_SHA256),
        _ => refused(),
    };
    let unbound = [
        ("health".to_owned(), None),
        ("resolve_project".to_owned(), None),
    ];
    let plain = ["--service-runtime-dir", &control, "progress"];
    let outcome = exchange(&installed.pointer, &plain, reply).await;
    assert_eq!(outcome.received, unbound);
    let target = &outcome.bodies[1]["resolve_project"]["target"]["registration"];
    assert_eq!(target["data_root"], default.as_str());
    change_service_image(&installed.program);
    let outcome = exchange(&installed.pointer, &plain, |method, _| {
        panic!("sent {method}")
    })
    .await;
    assert_eq!(outcome.error()["code"], "installation_not_found");
    assert_eq!(
        outcome.error()["message"],
        "No AIRK installation was found; pass --data-dir <project data folder>."
    );
    assert!(outcome.received.is_empty());
    // A named project or data folder borrows nothing from the damaged pair.
    for (option, value, field) in [
        ("--service-project", BINDING, "/binding/project"),
        ("--data-dir", &*chosen, "/registration/data_root"),
    ] {
        let outcome = exchange(
            &installed.pointer,
            &["--service-runtime-dir", &control, option, value, "progress"],
            reply,
        )
        .await;
        assert_eq!(outcome.received, unbound, "{option}");
        let target = &outcome.bodies[1]["resolve_project"]["target"];
        assert_eq!(target.pointer(field), Some(&Value::from(value)), "{option}");
    }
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
    let (exit, stdout, stderr) =
        execute_with(&installed.pointer, &["tools", "list"], b"", bad_signature());
    let error: Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(error["code"], "signature_unverified");
    assert_eq!(exit, 7);
    assert!(stdout.is_empty());
    assert!(!state(&installed.pointer).exists());
}

// SPDX-License-Identifier: Apache-2.0
//! What the command says about a stopped AIRK, and how it shows a report. The
//! stages behind the first are tested beside the test itself, in
//! `airk_ipc::agent_clients::check`.
use super::*;
use crate::cli::{Cli, Command, Io, Output, manage::mcp::McpCommand};
use airk_core::agent_clients::{
    check::{LineRange, OpenedCitation, TestedLocation},
    setup::NOT_OBSERVED,
};
use airk_ipc::agent_clients::UserEnv;
use clap::Parser;
use serde_json::{Value, json};
use std::fs;

const URL: &str = "http://127.0.0.1:57429/mcp";
const CONFIG: &str = "[mcp_servers.airk]\nurl = \"http://127.0.0.1:57429/mcp\"\n";

/// Run `airk mcp test codex` with private settings against this service.
fn run(service: Service, more: &[&str]) -> (u8, String, String) {
    let home = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let file = home.path().join(".codex/config.toml");
    fs::create_dir(home.path().join(".codex")).unwrap();
    fs::write(&file, CONFIG).unwrap();
    let cli =
        Cli::try_parse_from(["airk", "mcp", "test", "codex"].iter().chain(more).copied()).unwrap();
    let Command::Mcp {
        command: McpCommand::Test(command),
    } = cli.command
    else {
        panic!("the test command");
    };
    let settings = ClientSettings::new(UserEnv {
        home: Some(home.path().to_str().unwrap().into()),
        ..UserEnv::default()
    });
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let mut cx = Context {
        output: Output::Text,
        native_owner: true,
        io: &mut io,
    };
    let code = test(&mut cx, &settings, |_| Ok(service), command);
    assert_eq!(fs::read_to_string(&file).unwrap(), CONFIG);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (code, text(stdout), text(stderr))
}

fn record(kind: LogKind, code: Option<&str>) -> LogRecord {
    serde_json::from_value(json!({
        "schema": 1, "instance": "11".repeat(16), "observed_unix_ms": 5,
        "kind": kind, "count": 1, "code": code, "message": code,
    }))
    .unwrap()
}

#[test]
fn an_expired_bind_still_reports_all_stages() {
    let service = running(Instant::now(), || {
        Err(crate::cli::manage::refused(
            "service_transport",
            "binding expired",
        ))
    })
    .unwrap();
    let (exit, text, error) = run(service, &[]);
    assert_eq!(exit, ExitClass::ServiceMissing.code());
    assert!(error.is_empty(), "{error}");
    assert!(
        text.contains("AIRK did not answer in the time of this test."),
        "{text}"
    );
    for stage in ["Address", "Access", "Index", "Reading"] {
        assert!(
            text.lines()
                .any(|line| line.starts_with(stage) && line.ends_with("skipped")),
            "{text}"
        );
    }
}

/// Why AIRK does not run: each cause has its own code and what to do.
#[test]
fn a_stopped_airk_ends_the_test_at_its_first_stage() {
    let unfinished = || Some("installation_in_progress: setup 1 owns placement.".to_owned());
    let failed = || Some(record(LogKind::ServiceFailed, Some("catalog_storage_full")));
    for (unfinished, stopped, last, code, next) in [
        (
            unfinished(),
            true,
            failed(),
            "setup_unfinished",
            "Finish that setup, then test again.",
        ),
        // A saved Stop holds, whatever ended the last run.
        (
            None,
            true,
            failed(),
            "service_stopped",
            "Start it with: airk service start",
        ),
        (
            None,
            false,
            failed(),
            "service_start_failed",
            "Read why with: airk service logs",
        ),
        (
            None,
            false,
            Some(record(LogKind::ServiceStopped, None)),
            "service_not_running",
            "Start it with: airk service start",
        ),
        (
            None,
            false,
            None,
            "service_not_running",
            "Start it with: airk service start",
        ),
    ] {
        let down = || Down {
            unfinished: unfinished.clone(),
            stopped,
            last: last.clone(),
        };
        let (exit, stdout, stderr) = run(Service::down(down().ended()), &["--json"]);
        assert_eq!((exit, stderr.as_str()), (3, ""));
        let reply: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(reply["command"], "mcp test");
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["code"], code);
        assert_eq!(reply["error"]["hint"], next);
        assert_eq!(reply["data"]["verified"], false);
        assert_eq!(reply["data"]["note"], NOT_OBSERVED);
        let stages: Vec<_> = reply["data"]["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|stage| (stage["stage"].as_str().unwrap(), &stage["state"]))
            .collect();
        assert_eq!(
            stages,
            [
                ("service", &json!("failed")),
                ("endpoint", &json!("skipped")),
                ("access", &json!("skipped")),
                ("index", &json!("skipped")),
                ("retrieval", &json!("skipped")),
            ]
        );

        // A person reads the report, not an error.
        let (exit, stdout, stderr) = run(Service::down(down().ended()), &[]);
        assert_eq!((exit, stderr.as_str()), (3, ""));
        assert!(
            stdout.contains("\nService   failed\n  AIRK does not run"),
            "{stdout}"
        );
        assert!(stdout.contains(&format!("\n  Next: {next}\nAddress   skipped\n")));
        assert!(stdout.ends_with(&format!("\n{NOT_OBSERVED}\n")));
    }
}

#[test]
fn a_running_airk_without_an_address_or_of_another_version_is_told_apart() {
    let (exit, stdout, _) = run(
        Service {
            address: Ok(None),
            native: None,
        },
        &["--json"],
    );
    let reply: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(exit, 1);
    assert_eq!(reply["error"]["code"], "endpoint_unanswered");
    assert_eq!(reply["data"]["stages"][0]["state"], "passed");

    let other = Ended::failed(INCOMPATIBLE, "Another version.", "Update.");
    assert_eq!(run(Service::down(other), &[]).0, 4);
}

/// Every question to the service has the deadline of the command, also one that
/// asks for more time.
#[test]
fn every_question_ends_by_the_deadline_of_the_command() {
    use crate::cli::manage::Until;
    use airk_core::service::{ControlMethod, ControlResponse};
    use std::{cell::RefCell, time::Duration};
    struct Asked(RefCell<Vec<Option<Instant>>>);
    impl Native for Asked {
        fn ask_until(
            &self,
            _: ControlMethod,
            until: Option<Instant>,
        ) -> Result<ControlResponse, CliFailure> {
            self.0.borrow_mut().push(until);
            Ok(ControlResponse::Failure {
                code: "asked".into(),
            })
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let sooner = deadline - Duration::from_secs(1);
    let native = Until(Asked(RefCell::default()), deadline);
    let ask = |until| {
        native
            .ask_until(ControlMethod::AgentEndpoint {}, until)
            .unwrap()
    };
    ask(Some(deadline + Duration::from_secs(60)));
    ask(Some(sooner));
    native.ask(ControlMethod::AgentEndpoint {}).unwrap();
    assert_eq!(
        *native.0.0.borrow(),
        [Some(deadline), Some(sooner), Some(deadline)]
    );
}

/// Exit 0 needs all five stages.
#[test]
fn a_report_that_passed_is_the_answer() {
    let mut report = ConnectionReport {
        client: Client::Codex,
        scope: airk_core::agent_clients::Scope::User,
        file: r"\\?\C:\Users\someone\.codex\config.toml".into(),
        server_key: Some("airk".into()),
        url: Some(URL.into()),
        configured_scope: Some("Payments".into()),
        location: Some(TestedLocation {
            kind: LocationKind::Folder,
            name: "Payments".into(),
            folders: 1,
        }),
        tools: Some(6),
        verified: true,
        stages: Stage::ALL
            .map(|stage| StageReport {
                stage,
                state: StageState::Passed,
                code: "passed".into(),
                message: "Good.".into(),
                next: (stage == Stage::Index).then(|| "Update it.".into()),
            })
            .into(),
        citation: Some(OpenedCitation {
            path: "src/csv.rs".into(),
            lines: Some(LineRange { start: 87, end: 89 }),
        }),
        note: NOT_OBSERVED.into(),
    };
    let answer = outcome(&report).unwrap();
    assert_eq!(answer.data.get("verified"), Some(&json!(true)));
    assert_eq!(
        answer.text,
        format!(
            "Client         Codex
Settings file  C:\\Users\\someone\\.codex\\config.toml
Entry          \"airk\"
Address        {URL}
Starts in      folder \"Payments\"

Service   passed
  Good.
Address   passed
  Good.
Access    passed
  Good.
Index     passed
  Good.
  Next: Update it.
Reading   passed
  Good.

Opened \"src/csv.rs\":87-89

The connection works. {NOT_OBSERVED}
"
        )
    );

    report.verified = false;
    report.stages[4].state = StageState::NotTestable;
    let failure = outcome(&report).unwrap_err();
    assert_eq!(failure.class, ExitClass::Refused);
    assert!(failure.data.is_some());
}

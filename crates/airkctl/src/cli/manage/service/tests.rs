// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::Installation;
use airk_core::{
    identity::Sha256Digest,
    service_logs::{LogKind, ScopedLogPage},
};
use serde_json::Value;

fn state(service: Value) -> ServiceStatus {
    ServiceStatus {
        schema: STATUS_SCHEMA.into(),
        installation: Installation {
            state: InstallationState::Complete,
            airk_version: Some("1.2.3".into()),
            pair: None,
            install_id: None,
        },
        service: serde_json::from_value(service).unwrap(),
    }
}

#[test]
fn status_text_names_each_state() {
    for (service, line) in [
        (
            json!({"state": "unknown"}),
            "Service: unknown (no installation was found)\n",
        ),
        (json!({"state": "not_running"}), "Service: not running\n"),
        (
            json!({"state": "incompatible", "code": "version_mismatch"}),
            "Service: incompatible (version_mismatch)\n",
        ),
        (
            json!({"state": "running", "explicitly_stopped": true, "pending_lifecycle": null,
                "health": {"instance": "0a", "version": "1.2.3"}}),
            "Service: running (instance 0a, version 1.2.3)\nSaved stop: yes\nPending lifecycle: none\n",
        ),
        (
            json!({"state": "running", "explicitly_stopped": false,
                "pending_lifecycle": {"phase": "draining", "request": {"action": "restart"}},
                "health": {"instance": "0a", "version": "1.2.3"}}),
            "Service: running (instance 0a, version 1.2.3)\nSaved stop: no\nPending lifecycle: restart draining\n",
        ),
    ] {
        assert_eq!(
            status_text(&state(service)),
            format!("Installation: complete\n{line}")
        );
    }
}

fn record() -> LogRecord {
    LogRecord {
        schema: 1,
        instance: Incarnation::from_bytes([1; 16]),
        observed_unix_ms: 17,
        kind: LogKind::ServiceStarted,
        project: Some(Sha256Digest::from_bytes([2; 32])),
        job: None,
        count: 1,
        code: Some("started".into()),
        process: None,
        message: None,
        previous_exit: None,
    }
}

#[test]
fn folder_logs_keep_the_native_page() {
    let page = |records: Vec<LogRecord>| {
        Ok(ControlResponse::ScopedLogs {
            page: ScopedLogPage {
                schema: 1,
                project: Sha256Digest::from_bytes([0xa2; 32]),
                tail_truncated: !records.is_empty(),
                records,
            },
        })
    };
    let native = Library::new().script("scoped_logs", [page(vec![record()]), page(Vec::new())]);
    let docs = folders_of(&native, "Docs").remove(0);
    let shown = folder_logs(&native, &docs, 5).unwrap();
    assert_eq!(
        shown.text,
        format!(
            "17 ServiceStarted count=1 project={} code=started\nOlder records are not shown.\n",
            "02".repeat(32)
        )
    );
    let shown = data(Ok(shown));
    assert_eq!(shown["records"][0]["code"], "started");
    assert_eq!(shown["tail_truncated"], true);
    assert_eq!(
        native.changes.borrow()[0],
        json!({"scoped_logs": {"request": {"project": "a2".repeat(32), "limit": 5}}})
    );
    assert_eq!(
        folder_logs(&native, &docs, 5).unwrap().text,
        "No log records.\n"
    );
}

/// The export never replaces a file, and on Unix only its owner can read it.
#[test]
fn an_export_writes_only_a_new_file() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("logs.json");
    let bytes = write_new(&file, &json!({"records": []})).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"records\":[]}");
    assert_eq!(bytes, 14);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert!(write_new(&file, &json!({"records": [1]})).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"records\":[]}");
}

fn login(supported: bool, registered: bool) -> Reply {
    Ok(ControlResponse::LoginStartup {
        login: LoginStartupStatus {
            schema: 1,
            supported,
            registered,
            command: None,
            detail: None,
        },
    })
}

#[test]
fn settings_shows_and_changes_the_sign_in_startup() {
    let native = Library::new().script(
        "login_startup",
        [
            login(true, false),
            login(true, true),
            login(true, true),
            login(false, false),
            lost(),
        ],
    );
    let shown = settings(&native, None).unwrap();
    assert_eq!(shown.text, "Start when you sign in: off");
    assert_eq!(
        data(Ok(shown)),
        json!({"login": {"schema": 1, "supported": true, "registered": false}})
    );
    assert_eq!(
        settings(&native, Some(true)).unwrap().text,
        "Start when you sign in: on"
    );
    // The service answered, but the setting is not what was asked for.
    let unchanged = settings(&native, Some(false)).err().unwrap();
    assert_eq!(unchanged.class, ExitClass::Refused);
    assert_eq!(unchanged.error.code, "login_startup_unchanged");
    assert_eq!(
        unchanged.data.unwrap().into_value()["login"]["registered"],
        true
    );
    assert_eq!(
        settings(&native, Some(true)).unwrap().text,
        "AIRK cannot manage sign-in startup on this system."
    );
    assert_eq!(
        refusal_of(settings(&native, Some(true))),
        (
            ExitClass::OutcomeUnknown,
            "service_request_outcome_unknown".into()
        )
    );
    let actions: Vec<_> = native
        .changes
        .borrow()
        .iter()
        .map(|change| change["login_startup"]["action"].clone())
        .collect();
    assert_eq!(
        actions,
        ["status", "install", "uninstall", "install", "install"]
    );
}

#[test]
fn log_options_are_checked_by_the_parser() {
    use clap::Parser;
    let line = |arguments: &[&str]| {
        super::super::super::Cli::try_parse_from(
            ["airk", "service", "logs"].iter().chain(arguments),
        )
        .is_ok()
    };
    assert!(line(&[]) && line(&["--limit", "32", "--in", "Docs"]) && line(&["--export", "x"]));
    for bad in [
        &["--limit", "0"][..],
        &["--limit", "33"],
        &["--export", "x", "--in", "Docs"],
        &["--export", "x", "--limit", "3"],
    ] {
        assert!(!line(bad), "{bad:?}");
    }
}

fn review(damage: &[&str]) -> Review {
    Review {
        version: "1.2.3".into(),
        program: "/opt/airk".into(),
        damage: damage.iter().map(|line| (*line).into()).collect(),
        installer: "airk-1.2.3-installer".into(),
        signing: airk_core::install_record::Signing::Linux {
            signed: false,
            integrity: "sha256_owner_record".into(),
        },
    }
}

#[test]
fn a_repair_review_names_the_damage_and_the_released_file() {
    let sound = repair_review(&review(&[])).unwrap();
    assert_eq!(
        sound.text,
        "AIRK 1.2.3 in /opt/airk\nEvery program file is as installed.\n"
    );
    let damaged = repair_review(&review(&["airk is missing", "bin/x changed"])).unwrap();
    let digest = if cfg!(target_os = "linux") {
        " --sha256 <digest>"
    } else {
        ""
    };
    assert_eq!(
        damaged.text,
        format!(
            "AIRK 1.2.3 in /opt/airk\nProgram files that need repair:\n  airk is missing\n  bin/x changed\nDownload airk-1.2.3-installer from https://github.com/iokaio/airk/releases/tag/v1.2.3, then run:\n  airk service repair --installer <file>{digest}\n"
        )
    );
    assert_eq!(
        data(Ok(damaged)),
        json!({"version": "1.2.3", "program": "/opt/airk",
            "damage": ["airk is missing", "bin/x changed"], "installer": "airk-1.2.3-installer"})
    );
}

/// The Windows installer runs on after this command, so nothing here may say
/// that the repair is done.
#[test]
fn a_started_repair_is_finished_only_when_the_installer_says_so() {
    let running = json!({"started": true, "finished": false, "process_id": 7,
        "result": "C:/temp/installer-result.json"});
    let started = repair_started(&review(&[]), running.clone()).unwrap();
    assert_eq!(
        started.text,
        "The installer is running. It stops AIRK while it repairs it.\nIts result will be in C:/temp/installer-result.json.\nCheck it with: airk service status"
    );
    assert_eq!(data(Ok(started)), running);
    let done = json!({"started": true, "finished": true, "result": {"state": "complete"}});
    let finished = repair_started(&review(&[]), done).unwrap();
    assert_eq!(finished.text, "AIRK 1.2.3 is repaired.");
}

#[test]
fn a_digest_and_an_approval_belong_to_an_installer() {
    use clap::Parser as _;
    let parse = |options: &[&str]| {
        let line = [&["airk", "service", "repair"], options].concat();
        crate::cli::Cli::try_parse_from(line).is_ok()
    };
    assert!(parse(&[]));
    assert!(parse(&["--installer", "file", "--sha256", "0a", "--yes"]));
    assert!(!parse(&["--sha256", "0a"]));
    assert!(!parse(&["--yes"]));
}

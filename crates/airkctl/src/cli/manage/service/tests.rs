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
    let native = Library::new()
        .script(
            "login_startup",
            [
                login(true, false),
                login(true, true),
                login(true, true),
                Ok(ControlResponse::Failure {
                    code: "login_startup_unsupported".into(),
                }),
                login(false, false),
                Ok(ControlResponse::Failure {
                    code: "login_startup_unsupported".into(),
                }),
                login(false, false),
                login(false, false),
                lost(),
            ],
        )
        .script(
            "keep_running",
            [running(true, &[]), running(true, &[]), running(true, &[])],
        );
    let shown = settings(&native, None, None).unwrap();
    assert_eq!(
        shown.text,
        "Start when you sign in: off\nKeep running while nothing uses AIRK: on"
    );
    assert_eq!(
        data(Ok(shown)),
        json!({"login": {"schema": 1, "supported": true, "registered": false},
            "keep_running": true, "needed_by": []})
    );
    assert_eq!(
        settings(&native, Some(true), None).unwrap().text,
        "Start when you sign in: on\nKeep running while nothing uses AIRK: on"
    );
    // The service answered, but the setting is not what was asked for.
    let unchanged = settings(&native, Some(false), None).err().unwrap();
    assert_eq!(unchanged.class, ExitClass::Refused);
    assert_eq!(unchanged.error.code, "login_startup_unchanged");
    assert_eq!(
        unchanged.data.unwrap().into_value()["login"]["registered"],
        true
    );
    // This platform has no such setting: asking for a change is a refusal, and
    // looking at it is not.
    for wanted in [true, false] {
        let unsupported = settings(&native, Some(wanted), None).err().unwrap();
        assert_eq!(unsupported.class, ExitClass::Refused);
        assert_eq!(unsupported.error.code, "login_startup_unsupported");
        assert_eq!(
            unsupported.data.unwrap().into_value()["login"]["supported"],
            false
        );
    }
    let linux = "AIRK does not manage sign-in startup on Linux. Use --login-startup during a fresh installation.";
    let native_status = Library::new()
        .script(
            "login_startup",
            [Ok(serde_json::from_value(json!({
                "status": "login_startup",
                "login": {"schema": 1, "supported": false, "registered": false, "detail": linux}
            }))
            .unwrap())],
        )
        .script("keep_running", [running(true, &[])]);
    let answer = settings(&native_status, None, None).unwrap();
    assert_eq!(
        answer.text,
        format!("{linux}\nKeep running while nothing uses AIRK: on")
    );
    assert_eq!(answer.data.into_value()["login"]["detail"], linux);
    assert_eq!(
        settings(&native, None, None).unwrap().text,
        "AIRK does not manage sign-in startup here.\nKeep running while nothing uses AIRK: on"
    );
    assert_eq!(
        refusal_of(settings(&native, Some(true), None)),
        (
            ExitClass::OutcomeUnknown,
            "service_request_outcome_unknown".into()
        )
    );
    let actions: Vec<_> = native
        .changes
        .borrow()
        .iter()
        .filter_map(|change| change["login_startup"].get("action").cloned())
        .collect();
    assert_eq!(
        actions,
        [
            "status",
            "install",
            "uninstall",
            "install",
            "status",
            "uninstall",
            "status",
            "status",
            "install"
        ]
    );
}

#[test]
fn settings_reports_sign_in_refusal_guidance_in_text_and_json() {
    const MESSAGE: &str = "AIRK was started at sign-in. To turn this off, run `airk service settings --login off`. AIRK then restarts once.";
    for json in [false, true] {
        let wire =
            serde_json::from_value(json!({"status": "failure", "code": "login_startup_in_use"}))
                .unwrap();
        let native = Library::new().script("login_startup", [Ok(wire)]);
        let (code, stdout, stderr) = written(
            "service settings",
            json,
            settings(&native, Some(false), None),
        );
        assert_eq!(code, ExitClass::Refused.code());
        if json {
            let reply: Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(reply["error"]["code"], "login_startup_in_use");
            assert_eq!(reply["error"]["message"], MESSAGE);
            assert_eq!(
                reply["data"],
                json!({"status": "failure", "code": "login_startup_in_use"})
            );
            assert!(stderr.is_empty());
        } else {
            assert_eq!(stderr, format!("airk: {MESSAGE}\n"));
            assert!(stdout.is_empty());
        }
        assert_eq!(
            native.changes.borrow()[0],
            json!({"login_startup": {"action": "uninstall"}})
        );
    }
}

/// The instance that the sign-in entry started refuses to remove the entry.
/// One command restarts AIRK and removes it. Nothing else causes a restart.
#[test]
fn turning_sign_in_off_restarts_airk_only_when_the_entry_started_it() {
    use std::cell::RefCell;
    let in_use = || {
        Ok(ControlResponse::Failure {
            code: "login_startup_in_use".into(),
        })
    };
    let failed = || {
        Ok(ControlResponse::Failure {
            code: "login_startup_failed".into(),
        })
    };
    let calls = RefCell::new(Vec::new());
    let run = |wanted: Option<bool>, replies: Vec<Reply>, restart: Result<(), CliFailure>| {
        calls.borrow_mut().clear();
        let native = Library::new()
            .script("login_startup", replies)
            .script("keep_running", [running(true, &[])]);
        after_restart_if_in_use(
            wanted,
            &"first",
            |running| {
                calls.borrow_mut().push(*running);
                settings(&native, wanted, None)
            },
            |refused| {
                assert_eq!(*refused, "first");
                calls.borrow_mut().push("restart");
                restart.map(|()| "second")
            },
        )
    };

    let off = run(Some(false), vec![in_use(), login(true, false)], Ok(())).unwrap();
    assert_eq!(*calls.borrow(), ["first", "restart", "second"]);
    assert_eq!(
        off.text,
        "AIRK restarted once because it was started at sign-in.\nStart when you sign in: off\nKeep running while nothing uses AIRK: on"
    );
    assert_eq!(data(Ok(off))["login"]["registered"], false);

    // Still refused after the restart: the refusal is the answer, without a loop.
    let again = run(Some(false), vec![in_use(), in_use()], Ok(()));
    assert_eq!(again.err().unwrap().error.code, "login_startup_in_use");
    assert_eq!(*calls.borrow(), ["first", "restart", "second"]);

    // A restart that fails is reported, and the setting is not tried again.
    let stuck = refused("restart_failed", "AIRK did not stop.");
    let unfinished = run(Some(false), vec![in_use()], Err(stuck));
    assert_eq!(unfinished.err().unwrap().error.code, "restart_failed");
    assert_eq!(*calls.borrow(), ["first", "restart"]);

    for (wanted, replies) in [
        (Some(false), vec![login(true, false)]),
        (Some(false), vec![failed()]),
        (Some(true), vec![login(true, true)]),
        (None, vec![login(true, true)]),
    ] {
        let _ = run(wanted, replies, Ok(()));
        assert_eq!(*calls.borrow(), ["first"], "{wanted:?}");
    }
}

fn running(keep_running: bool, needed_by: &[ServiceNeed]) -> Reply {
    Ok(ControlResponse::KeepRunning {
        keep_running,
        needed_by: needed_by.to_vec(),
    })
}

/// `off` does nothing while a folder is watched, and a new folder is watched.
/// So the answer says what keeps AIRK running.
#[test]
fn settings_changes_keep_running_from_the_saved_choice_and_says_why_airk_stays() {
    let native = Library::new()
        .script(
            "login_startup",
            std::array::from_fn::<_, 4, _>(|_| login(true, false)),
        )
        .script(
            "keep_running",
            [
                running(true, &[]),
                running(
                    false,
                    &[
                        ServiceNeed::WatchedFolders,
                        ServiceNeed::Connection,
                        ServiceNeed::BrowserSession,
                    ],
                ),
                running(false, &[]),
                running(true, &[]),
                Ok(ControlResponse::Failure {
                    code: "settings_changed".into(),
                }),
                running(true, &[]),
            ],
        );
    let changed = settings(&native, None, Some(false)).unwrap();
    assert_eq!(
        changed.text,
        "Start when you sign in: off\n\
         Keep running while nothing uses AIRK: off\n\
         AIRK keeps running now because:\n  \
         it watches at least one folder. To change that, use airk folder edit <folder> --watch off.\n  \
         an agent or a browser is connected.\n  \
         you are signed in to AIRK in a browser."
    );
    assert_eq!(
        data(Ok(changed))["needed_by"],
        json!(["watched_folders", "connection", "browser_session"])
    );
    // The saved choice is already the wanted one: nothing is sent.
    assert_eq!(
        settings(&native, None, Some(false)).unwrap().text,
        "Start when you sign in: off\n\
         Keep running while nothing uses AIRK: off\n\
         Nothing uses AIRK now. It ends after 3 minutes without use."
    );
    assert_eq!(
        refusal_of(settings(&native, None, Some(false))),
        (ExitClass::Refused, "settings_changed".into())
    );
    settings(&native, None, None).unwrap();
    let changes: Vec<_> = native
        .changes
        .borrow()
        .iter()
        .filter_map(|change| change["keep_running"].get("change").cloned())
        .collect();
    let off = json!({"from": true, "to": false});
    assert_eq!(json!(changes), json!([off, off]));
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

#[test]
fn settings_reports_the_typed_sign_in_ownership_remedy() {
    const CODE: &str = "login_startup_ownership_unproven";
    const MESSAGE: &str = "launchd absence unverified. Check the AIRK entry in the system sign-in settings before trying again.";
    const SHOWN: &str = "launchd absence unverified. Check the AIRK entry in the system sign-in settings before trying again.\\u{a}";
    for json in [false, true] {
        let wire = serde_json::from_value(json!({
            "status": "login_startup_refused", "code": CODE, "message": format!("{MESSAGE}\n")
        }))
        .unwrap();
        let native = Library::new().script("login_startup", [Ok(wire)]);
        let (code, stdout, stderr) = written(
            "service settings",
            json,
            settings(&native, Some(false), None),
        );
        assert_eq!(code, ExitClass::Refused.code());
        if json {
            let envelope: Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(envelope["error"]["code"], CODE);
            assert_eq!(envelope["error"]["message"], SHOWN);
            assert!(stderr.is_empty());
        } else {
            assert_eq!(stderr, format!("airk: {SHOWN}\n"));
            assert!(stdout.is_empty());
        }
    }
}

#[test]
fn reviewed_startup_requires_one_setting_and_preserves_the_native_remedy() {
    use crate::cli::Cli;
    use clap::Parser;
    for flags in [
        vec![
            "--setup",
            "--login",
            "on",
            "--keep-running",
            "off",
            "--preview",
            "--json",
        ],
        vec!["--setup", "--login", "on", "--preview"],
    ] {
        assert!(
            Cli::try_parse_from(["airk", "service", "settings"].into_iter().chain(flags)).is_err()
        );
    }
    assert_eq!(
        startup_request(Some(true), None, false, None)
            .unwrap_err()
            .error
            .code,
        "review_required",
    );
    let native = Library::new().script(
        "startup_settings",
        [Ok(ControlResponse::LoginStartupRefused {
            code: "login_startup_ownership_unproven".into(),
            message: "AIRK cannot prove ownership: Review the entry in sign-in settings.".into(),
        })],
    );
    let error = reviewed_settings(
        &native,
        StartupRequest::Apply {
            setting: StartupSetting::Login,
            to: true,
            request_id: "test".into(),
        },
    )
    .unwrap_err();
    assert_eq!(error.error.code, "login_startup_ownership_unproven");
    assert!(
        error
            .error
            .message
            .contains("Review the entry in sign-in settings.")
    );
}

macro_rules! startup_guidance_case {
    ($test:ident, $code:literal, $expected:literal) => {
        #[test]
        fn $test() {
            let native = Library::new().script(
                "startup_settings",
                [Ok(ControlResponse::Failure { code: $code.into() })],
            );
            let refusal = reviewed_settings(&native, StartupRequest::Status {}).unwrap_err();
            assert_eq!(refusal.error.code, $code);
            assert_eq!(refusal.error.message, $expected);
        }
    };
}

startup_guidance_case!(
    reviewed_startup_settings_unavailable,
    "settings_unavailable",
    "AIRK could not review the startup setting."
);
startup_guidance_case!(
    reviewed_startup_login_not_installed,
    "login_startup_not_installed",
    "This service does not run from an AIRK installation's state folder. Open the intended installation to change sign-in startup."
);
startup_guidance_case!(
    reviewed_startup_login_identity_mismatch,
    "login_startup_identity_mismatch",
    "The installation changed before AIRK could change its sign-in entry. Run airk service status to check the active installation."
);
startup_guidance_case!(
    reviewed_startup_login_failed,
    "login_startup_failed",
    "AIRK could not confirm the sign-in startup result. Run airk service settings to check its status."
);
startup_guidance_case!(
    reviewed_startup_login_unavailable,
    "login_startup_unavailable",
    "AIRK could not confirm the sign-in startup result. Run airk service settings to check its status."
);

startup_guidance_case!(
    reviewed_startup_review_changed,
    "review_changed",
    "The setting changed. Review it again."
);
startup_guidance_case!(
    reviewed_startup_review_expired,
    "review_expired",
    "This review expired. Review the setting again."
);

#[test]
fn reviewed_startup_login_unsupported_preserves_the_platform_detail() {
    const DETAIL: &str = "AIRK does not manage sign-in startup on Linux. Use --login-startup during a fresh installation.";
    let native = Library::new().script(
        "startup_settings",
        [Ok(ControlResponse::LoginStartupRefused {
            code: "login_startup_unsupported".into(),
            message: DETAIL.into(),
        })],
    );
    let refusal = reviewed_settings(
        &native,
        StartupRequest::Preview {
            setting: StartupSetting::Login,
            to: true,
        },
    )
    .unwrap_err();
    assert_eq!(refusal.error.code, "login_startup_unsupported");
    assert_eq!(refusal.error.message, DETAIL);
}

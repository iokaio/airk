// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::json;

mod named_commands;

#[cfg(windows)]
#[test]
fn portable_open_with_a_missing_endpoint_never_uses_a_verified_managed_pair() -> anyhow::Result<()>
{
    use crate::install::{
        self, Discovery,
        tests::{accept, managed_windows_fixture},
    };

    let client = std::fs::read(std::env::current_exe()?)?;
    let managed = managed_windows_fixture(VERSION, &client);
    drop(client);
    let Discovery::Verified(verified) = install::read(&managed.pointer, accept) else {
        panic!("expected a verified managed record");
    };
    assert!(pair_exact(&verified.record));
    let service_bytes = std::fs::read(&verified.airk)?;
    let pointer_bytes = std::fs::read(&managed.pointer)?;
    let extract = airk_ipc::test_support::PrivateTempDir::new()?;
    let control = extract.path().join(".airk-portable/control");
    std::fs::create_dir_all(&control)?;
    let managed_control = PathBuf::from(&verified.record.locations.state);

    // This is the post-start open path. Losing the portable endpoint must not
    // discover or launch the otherwise matching managed pair.
    let pointer = managed.pointer.clone();
    let attempts = std::rc::Rc::new(std::cell::Cell::new(0));
    let observed = attempts.clone();
    let Ok(Cli {
        command: Command::Open(command),
        ..
    }) = Cli::try_parse_from(["airk", "open"])
    else {
        panic!("an open command");
    };
    let outcome = install::with_fixture_discovery(
        move || {
            observed.set(observed.get() + 1);
            install::read(&pointer, accept)
        },
        || {
            let probe = crate::service::request(&control, ControlMethod::Health, VERSION);
            assert!(probe.is_err_and(|line| line.class == ExitClass::ServiceMissing));
            manage::open::open(&control, &command, None)
        },
    );
    let Err(failure) = outcome else {
        panic!("the portable control endpoint is missing");
    };
    assert_eq!(failure.class, ExitClass::ServiceMissing);
    assert_eq!(failure.error.code, "service_unavailable");
    assert_eq!(attempts.get(), 0);
    assert!(control.read_dir()?.next().is_none());
    assert!(!managed_control.exists());
    assert_eq!(std::fs::read(verified.airk)?, service_bytes);
    assert_eq!(std::fs::read(managed.pointer)?, pointer_bytes);
    Ok(())
}

/// The public document of one `--json` run.
fn document(stdout: &str) -> Value {
    serde_json::from_str(stdout).unwrap_or_else(|_| panic!("one document: {stdout}"))
}

/// `doctor` and `service status` report a missing installation; neither
/// starts anything.
#[test]
fn doctor_and_status_report_an_absent_installation() {
    let (code, stdout, stderr) = run_line(&["service", "status", "--json"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let status = document(&stdout);
    assert_eq!(status["command"], "service status");
    assert_eq!(
        status["data"]["installation"],
        json!({"state": "not_found"})
    );
    assert_eq!(status["data"]["service"], json!({"state": "unknown"}));
    let (code, stdout, stderr) = run_line(&["doctor", "--json"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let doctor = document(&stdout);
    assert_eq!(
        doctor["data"]["installation"],
        status["data"]["installation"]
    );
    assert_eq!(doctor["data"]["service"], status["data"]["service"]);
    assert_eq!(doctor["data"]["storage"]["state"], "unavailable");
}

/// An explicit endpoint is a target of its own. No command looks for the
/// installed pair, and the checks and stops do not start a service there.
#[test]
fn an_explicit_target_stays_isolated() {
    let directory = tempfile::tempdir().unwrap();
    let control = directory.path().join("absent-control");
    let explicit = ["--service-runtime-dir", control.to_str().unwrap(), "--json"];
    let run_explicit = |args: &[&str]| {
        online_admission::with_probe(
            |_| panic!("a check must not use automatic admission"),
            || {
                run_line_with_discovery(&[args, explicit.as_slice()].concat(), || {
                    panic!("an explicit target must not discover the installed pair")
                })
            },
        )
    };
    let (code, stdout, stderr) = run_explicit(&["doctor"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let report = document(&stdout);
    assert_eq!(report["data"]["installation"]["state"], "unverified");
    assert_eq!(report["data"]["service"]["state"], "not_running");
    for (args, name) in [
        (&["doctor", "--in", "Fixture"][..], "doctor"),
        (&["service", "settings"], "service settings"),
        (&["service", "stop"], "service stop"),
        (&["open", "--url"], "open"),
    ] {
        let (code, stdout, stderr) = run_explicit(args);
        assert_eq!((code, stderr.as_str()), (3, ""), "{args:?}");
        let refused = document(&stdout);
        assert_eq!(refused["ok"], false, "{args:?}");
        assert_eq!(refused["command"], name);
        assert_eq!(refused["error"]["code"], "service_unavailable", "{args:?}");
    }
    assert!(!control.exists());
}

#[test]
fn an_absent_explicit_folder_preview_does_not_discover_an_installation() {
    let directory = tempfile::tempdir().unwrap();
    let control = directory.path().join("absent-control");
    let storage = directory.path().join("new-storage");
    let (code, stdout, stderr) = run_line_with_discovery(
        &[
            "--service-runtime-dir",
            control.to_str().unwrap(),
            "folder",
            "add",
            directory.path().to_str().unwrap(),
            "--name",
            "Fixture",
            "--storage",
            storage.to_str().unwrap(),
            "--preview",
            "--json",
        ],
        || panic!("an absent explicit target must not discover the installed pair"),
    );
    assert_eq!((code, stderr.as_str()), (3, ""), "{stdout}");
    let refused = document(&stdout);
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["error"]["code"], "service_unavailable");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("this runtime directory")
    );
    assert!(!control.exists());
    assert!(!storage.exists());
}

#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
#[test]
fn production_cli_refuses_portable_fixture_selector() {
    let root = if cfg!(windows) {
        "C:/private-i4"
    } else {
        "/private-i4"
    };
    let error = Cli::try_parse_from(["airk", "--fixture-i4-root", root, "service", "status"])
        .err()
        .expect("production parser accepted a fixture selector");
    assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
}

#[test]
fn busy_read_refusals_give_cli_and_terminal_retry_guidance() {
    for response in [
        ControlResponse::registry_busy(),
        ControlResponse::Failure {
            code: "registry_busy".into(),
        },
    ] {
        let line = crate::service::refusal(&response);
        assert_eq!(line.code, "registry_busy");
        assert!(line.retryable);
        assert_eq!(
            line.message,
            "AIRK is already handling other work. Wait for the current work to finish, then try again."
        );
    }
}

#[test]
fn startup_failure_uses_i2_without_constructing_the_parser() {
    for output in ["json", "text"] {
        let args = ["airk", "--output", output, "status"].map(OsString::from);
        let mut stderr = Vec::new();
        assert_eq!(startup_failure(&args, &mut stderr, "thread unavailable"), 8);
        if output == "json" {
            let line: Value = serde_json::from_slice(&stderr).unwrap();
            assert_eq!(line["class"], "internal");
            assert_eq!(line["code"], "internal");
            assert_eq!(line["retryable"], false);
            assert_eq!(line["message"], "thread unavailable");
        } else {
            assert_eq!(stderr, b"airk: thread unavailable\n");
        }
    }
}

/// Run a command line in process; returns (exit, stdout, stderr).
fn run_line(arguments: &[&str]) -> (u8, String, String) {
    run_line_with_discovery(arguments, || crate::install::Discovery::NotFound)
}

fn run_line_with_discovery(
    arguments: &[&str],
    discover: impl FnMut() -> crate::install::Discovery + 'static,
) -> (u8, String, String) {
    // Parser/output fixtures never discover the user's real installation.
    crate::install::with_fixture_discovery(discover, || run_line_with_pointer(arguments))
}

fn run_line_with_pointer(arguments: &[&str]) -> (u8, String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let mut line = vec![OsString::from("airk")];
    line.extend(arguments.iter().map(OsString::from));
    let code = run(line, &mut io);
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

fn assert_portable_registration_refusal(arguments: &[&str]) {
    let fixture = crate::install::tests::portable_registration_fixture();
    // The historical record and pointer are valid even without the recorded
    // portable executables. Neither invocation should reach image discovery.
    let before = std::fs::read(&fixture.pointer).unwrap();
    let record = fixture.program.join("install-record.json");
    let record_bytes = std::fs::read(&record).unwrap();
    let (code, stdout, stderr) =
        crate::install::with_fixture_pointer(&fixture.pointer, Ok(()), || {
            run_line_with_pointer(arguments)
        });
    assert_eq!(
        code,
        ExitClass::InstallationUnverified.code(),
        "{stdout}{stderr}"
    );
    assert!(
        stderr.contains("portable_registration_retired"),
        "{stdout}{stderr}"
    );
    assert!(
        stderr.contains(&fixture.pointer.display().to_string()),
        "{stdout}{stderr}"
    );
    assert_eq!(std::fs::read(&fixture.pointer).unwrap(), before);
    assert_eq!(std::fs::read(record).unwrap(), record_bytes);
}

#[test]
fn service_uninstall_refuses_retired_portable_registration_before_image_discovery() {
    assert_portable_registration_refusal(&["service", "uninstall", "--yes"]);
}

#[test]
fn service_repair_refuses_retired_portable_registration_before_inventory_review() {
    assert_portable_registration_refusal(&["service", "repair"]);
}

fn assert_active_journal_refusal(
    arguments: &[&str],
    fixture: &crate::install::tests::Fixture,
    error_code: &str,
    file: &Path,
) {
    let journal_bytes = std::fs::read(file).unwrap();
    let before = std::fs::read(&fixture.pointer).ok();
    let record = fixture.program.join("install-record.json");
    let record_bytes = std::fs::read(&record).unwrap();
    let (code, stdout, stderr) =
        crate::install::with_fixture_pointer(&fixture.pointer, Ok(()), || {
            run_line_with_pointer(arguments)
        });
    assert_eq!(code, 7, "{stdout}{stderr}");
    let error: Value = if arguments.contains(&"--json") {
        assert!(stderr.is_empty(), "{stderr}");
        let reply: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(reply["schema"], "airk.cli/1");
        assert_eq!(reply["command"], "service repair");
        assert_eq!(reply["ok"], false);
        reply["error"].clone()
    } else {
        assert!(stdout.is_empty(), "{stdout}");
        let line: Value = serde_json::from_str(&stderr).unwrap();
        assert_eq!(line["class"], "installation_unverified", "{stderr}");
        line
    };
    assert_eq!(error["code"], error_code);
    assert_eq!(error["retryable"], false);
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(&file.display().to_string()), "{message}");
    assert!(!message.contains("current.json"), "{message}");
    assert_eq!(std::fs::read(file).unwrap(), journal_bytes);
    assert_eq!(std::fs::read(&fixture.pointer).ok(), before);
    assert_eq!(std::fs::read(record).unwrap(), record_bytes);
    assert!(!fixture.pointer.with_file_name("install.lock").exists());
}

#[test]
fn service_repair_checks_active_setup_before_portable_pointer_or_inventory() {
    let repair = ["service", "repair", "--json"];
    for applied in [false, true] {
        let fixture = crate::install::tests::portable_registration_fixture();
        let journal = crate::install::tests::write_portable_removal_journal(&fixture, applied);
        assert_active_journal_refusal(&repair, &fixture, "portable_registration_retired", &journal);
    }

    let fixture = crate::install::tests::portable_registration_fixture();
    let journal = fixture.pointer.with_file_name("active-setup.json");
    airk_ipc::private_record::write_private(
        journal.parent().unwrap(),
        "active-setup.json",
        b"{",
        airk_core::install_record::setup_recovery::MAX_RECOVERY_BYTES,
        false,
    )
    .unwrap();
    assert_active_journal_refusal(&repair, &fixture, "setup_owner_refused", &journal);
}

#[test]
fn service_uninstall_reports_retirement_for_an_active_portable_removal() {
    let fixture = crate::install::tests::portable_registration_fixture();
    let journal = crate::install::tests::write_portable_removal_journal(&fixture, true);
    assert_active_journal_refusal(
        &["service", "uninstall", "--yes", "--output", "json"],
        &fixture,
        "portable_registration_retired",
        &journal,
    );
}

#[cfg(windows)]
#[test]
fn pending_uninstall_reports_how_to_continue_if_no_receipt_appears() {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let mut cx = Context {
        output: Output::Json,
        native_owner: true,
        io: &mut io,
    };
    let value = serde_json::json!({"started": true, "receipt": r"C:\private\receipt.json"});
    let result = crate::uninstall::UninstallResult::new(
        value.clone(),
        Path::new("airk-setup.exe"),
        airk_core::identity::Sha256Digest::from_bytes([0; 32]),
        Path::new("operation-request.json"),
    );
    assert_eq!(private::report_uninstall(&mut cx, &result), 0);
    assert_eq!(serde_json::from_slice::<Value>(&stdout).unwrap(), value);
    let text = String::from_utf8(stderr).unwrap();
    assert!(text.contains(r"C:\private\receipt.json"), "{text}");
    assert!(text.contains("If the receipt does not appear"), "{text}");
    assert!(text.contains("run the AIRK uninstaller again"), "{text}");
}

#[cfg(unix)]
#[test]
fn unix_purge_flushes_its_json_before_cleanup_and_keeps_the_removal_status() -> anyhow::Result<()> {
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    use sha2::{Digest, Sha256};

    struct Delivery {
        result: PathBuf,
        queued: Vec<u8>,
        broken: bool,
    }

    impl io::Write for Delivery {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.queued.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.broken {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            std::fs::write(&self.result, &self.queued)
        }
    }

    let script = br#"#!/bin/sh
[ "$5" = --retire-finished-setup ] || exit 87
base=${0%/*}
[ "$4" = "$base/operation-request.json" ] || exit 88
[ ! -e "$base/operation.json" ] || exit 89
grep -Fq '"started":true' "$base/result.json" || exit 90
if ! grep -Fxq 'confirmed original request' "$4" 2>/dev/null; then
    printf 'original removal request could not be verified\n' >&2
    exit 91
fi
rm "$4" "$base/receipt.json"
"#;
    let confirmed = "confirmed original request\n";
    for (original, broken) in [
        (Some(confirmed), false),
        (Some("changed\n"), false),
        (None, false),
        (Some(confirmed), true),
    ] {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let image = root.join("airk-setup");
        let receipt = root.join("receipt.json");
        let delivered = root.join("result.json");
        let request = root.join("operation-request.json");
        let admission = root.join("operation.json");
        std::fs::write(&receipt, b"confirmed receipt")?;
        if let Some(original) = original {
            std::fs::write(&request, original)?;
        }
        std::fs::write(&image, script)?;
        std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o700))?;
        let value = serde_json::json!({
            "started": true, "delete_indexes": "purge", "receipt": receipt, "operation": admission
        });
        let result = crate::uninstall::UninstallResult::new(
            value.clone(),
            &image,
            airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(script).into()),
            &admission,
        );

        let mut output = Delivery {
            result: delivered.clone(),
            queued: Vec::new(),
            broken,
        };
        let mut stderr = Vec::new();
        let mut io = Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut output,
            stderr: &mut stderr,
            full_responses: false,
            window_scope: false,
        };
        let mut cx = Context {
            output: Output::Json,
            native_owner: true,
            io: &mut io,
        };
        let status = private::report_uninstall(&mut cx, &result);
        if broken {
            assert_ne!(status, 0);
            assert!(!delivered.exists());
            assert!(receipt.exists());
            assert_eq!(std::fs::read_to_string(request)?, confirmed);
            continue;
        }
        assert_eq!(status, 0);
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(delivered)?)?,
            value
        );
        let text = String::from_utf8(stderr)?;
        let notice = "AIRK removal finished. Setup will report any files it kept.\n";
        if original == Some(confirmed) {
            assert_eq!(text, notice);
            assert!(!request.exists());
            assert!(!receipt.exists());
        } else {
            assert!(text.starts_with(notice), "{text}");
            assert!(
                text.contains("original removal request could not be verified"),
                "{text}"
            );
            assert!(
                text.contains(&format!("kept setup files at {}", request.display())),
                "{text}"
            );
            assert!(!text.contains("operation.json"), "{text}");
            assert_eq!(std::fs::read_to_string(request).ok().as_deref(), original);
            assert!(receipt.exists());
        }
    }
    Ok(())
}

/// A wrong word lists the right ones, in text and in the document.
#[test]
fn an_invalid_choice_lists_the_valid_ones() {
    let (code, stdout, text) = run_line(&["open", "no-such-page"]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    for word in ["[PAGE]", "Choose one of", "admin", "diagnostics"] {
        assert!(text.contains(word), "{text}");
    }
    assert!(!text.contains("no-such-page"), "{text}");
    let (code, stdout, stderr) = run_line(&["open", "other-invalid", "--json"]);
    assert_eq!((code, stderr.as_str()), (2, ""));
    let refused = document(&stdout);
    assert_eq!(refused["command"], "open");
    assert_eq!(refused["error"]["code"], "usage");
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(!message.contains("other-invalid") && message.contains("Choose one of"));
}

#[test]
fn version_answers_locally_in_both_formats() {
    let (code, stdout, stderr) = run_line(&["--version"]);
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (0, &*format!("airk {VERSION}\n"), "")
    );
    let (code, stdout, _) = run_line(&["version"]);
    assert_eq!(code, 0);
    assert!(stdout.starts_with(&format!("airk {VERSION} (AIRK Service)\n")));
    let (code, stdout, _) = run_line(&["version", "--json"]);
    assert_eq!(code, 0);
    let version = document(&stdout);
    assert_eq!(version["schema"], "airk.cli/1");
    assert_eq!(version["command"], "version");
    assert_eq!(version["data"]["version"], VERSION);
    assert_eq!(
        version["data"]["capabilities"],
        json!([
            "session/2",
            "events/1",
            "journal/1",
            "tools/1",
            "agents/1",
            "agents-launch/1",
            "agents-verify/1",
            "admin-launch/1",
            "window-scope/1",
            "admin-management/1"
        ])
    );
}

/// Argument errors exit 2 and name the command they belong to.
#[test]
fn argument_errors_exit_2() {
    for invalid in [
        &["nothing-like-this"][..],
        &["search"],
        &["folder"],
        &["folder", "list", "--bogus"],
        &["job", "show", "17"],
        &["service", "logs", "--limit", "33"],
    ] {
        let (code, stdout, stderr) = run_line(invalid);
        assert_eq!((code, stdout.as_str()), (2, ""), "{invalid:?}");
        assert!(stderr.starts_with("airk: "), "{stderr}");
    }
    let (_, stdout, _) = run_line(&["folder", "add", "--json"]);
    let refused = document(&stdout);
    assert_eq!(refused["command"], "folder add");
    assert_eq!(refused["error"]["code"], "usage");
    assert_eq!(refused["error"]["retryable"], false);
}

/// The earlier selection and output options left the public commands.
#[test]
fn a_public_command_refuses_the_earlier_global_options() {
    let binding = "ab".repeat(32);
    for (option, value) in [
        ("--output", "json"),
        ("--output", "text"),
        ("--root", "."),
        ("--collection", "default"),
        ("--data-dir", "."),
        ("--service-project", &*binding),
    ] {
        for command in [&["folder", "list"][..], &["search", "x"], &["doctor"]] {
            let line = [command, &[option, value]].concat();
            let (code, stdout, stderr) =
                run_line_with_discovery(&line, || panic!("the option is refused first"));
            assert_eq!(code, 2, "{line:?}");
            // An earlier script that asked for JSON reads its refusal as JSON.
            assert_eq!(stdout.is_empty(), value != "json", "{line:?}");
            assert!((stdout + &stderr).contains(option), "{line:?}");
        }
    }
    // A private command keeps them, with its bare document.
    let (code, stdout, stderr) = run_line(&["--output", "json", "service", "health"]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    let line: Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(line["class"], "usage");
    assert!(line.get("ok").is_none(), "a bare error line: {line}");
}

/// Without an installation or a service, every online command exits 3.
#[test]
fn a_missing_installation_or_service_exits_3() {
    let fixture = tempfile::tempdir().unwrap();
    let missing = fixture.path().join("absent-control");
    let missing = missing.to_str().unwrap();
    for command in [
        &["search", "x", "--in", "Docs"][..],
        &["folder", "list"],
        &["index", "status", "--in", "Docs"],
        &["job", "list"],
        &["mcp", "access", "list"],
    ] {
        let json = [command, &["--json"]].concat();
        let (code, stdout, _) = run_line(&json);
        assert_eq!(code, 3, "{command:?}");
        assert_eq!(
            document(&stdout)["error"]["code"],
            "installation_not_found",
            "{command:?}"
        );
        let (code, stdout, _) =
            run_line(&[&json[..], &["--service-runtime-dir", missing]].concat());
        assert_eq!(code, 3, "{command:?}");
        let refused = document(&stdout);
        assert_eq!(
            refused["error"]["code"], "service_unavailable",
            "{command:?}"
        );
    }
    assert!(!Path::new(missing).exists());
}

/// Predecessor hooks and their removal stay served and hidden.
#[test]
fn private_commands_parse_and_are_not_shown() {
    for private in [
        &["session"][..],
        &["hook", "claude"],
        &["agents", "hooks", "remove-all"],
        &["service", "rpc", "--stdin"],
        &["service", "uninstall", "--yes"],
    ] {
        let line = std::iter::once("airk").chain(private.iter().copied());
        assert!(Cli::try_parse_from(line).is_ok(), "{private:?}");
    }
    let catalog = help_catalog();
    for hidden in [
        "session",
        "hook",
        "agents",
        "editor",
        "workbench",
        "service rpc",
    ] {
        assert!(!catalog.contains_key(hidden), "{hidden}");
    }
    assert_eq!(
        run_line(&["hook", "claude", "stop"]),
        (0, String::new(), String::new())
    );
}

#[test]
fn plain_drops_only_the_verbatim_drive_prefix() {
    assert_eq!(
        plain(PathBuf::from(r"\\?\D:\tools\airk.exe")),
        PathBuf::from(r"D:\tools\airk.exe")
    );
    assert_eq!(
        plain(PathBuf::from(r"\\?\UNC\server\share\airk.exe")),
        PathBuf::from(r"\\?\UNC\server\share\airk.exe")
    );
    assert_eq!(
        plain(PathBuf::from("/usr/local/bin/airk")),
        PathBuf::from("/usr/local/bin/airk")
    );
}

/// C11a: the embedded `airk-mcp` help catalog is exactly this parser's help.
#[test]
fn help_catalog_matches_the_embedded_airk_mcp_catalog() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../airk-mcp/src/help/cli_commands.json");
    // Clap renders the whole tree; give it a thread with room to do so.
    let catalog = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(help_catalog)
        .unwrap()
        .join()
        .unwrap();
    assert!(catalog.contains_key("mcp connect"));
    assert!(!catalog.keys().any(|key| key.starts_with("runtime")));
    let text = serde_json::to_string_pretty(&catalog).unwrap() + "\n";
    if std::env::var_os("AIRK_WRITE_CLI_HELP").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let saved = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        saved == text,
        "regenerate with AIRK_WRITE_CLI_HELP=1 cargo test -p airkctl --lib help_catalog"
    );
}

/// `docs/cli-reference.md` is generated from this parser (split Phase 4; it
/// documented `airk` before the user CLI moved here).
fn cli_reference() -> String {
    let catalog = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(help_catalog)
        .unwrap()
        .join()
        .unwrap();
    let title = |name: &str| {
        if name.is_empty() {
            CLI_NAME.to_owned()
        } else {
            format!("{CLI_NAME} {name}")
        }
    };
    let mut text = String::from(
        "# AIRK CLI reference\n\n<!-- Generated from the client parser by `cargo test -p airkctl --lib cli_reference`; do not edit. Set AIRK_WRITE_CLI_REFERENCE=1 to regenerate. -->\n\nEvery public `airk` command and subcommand, exactly as `airk <command> --help` prints it. For concepts and workflows, see [Running AIRK headless](headless-cli.md) and [the CLI guide](cli.md).\n\n## Contents\n\n",
    );
    for name in catalog.keys() {
        let title = title(name);
        text.push_str(&format!("- [`{title}`](#{})\n", title.replace(' ', "-")));
    }
    for (name, help) in &catalog {
        text.push_str(&format!(
            "\n## {}\n\n```text\n{}\n```\n",
            title(name),
            help.trim_end()
        ));
    }
    text.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[test]
fn cli_reference_documents_every_public_command() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli-reference.md");
    let expected = cli_reference();
    if std::env::var_os("AIRK_WRITE_CLI_REFERENCE").is_some() {
        std::fs::write(&path, &expected).unwrap();
    }
    let saved = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        saved == expected,
        "regenerate with AIRK_WRITE_CLI_REFERENCE=1 cargo test -p airkctl --lib cli_reference"
    );
}

#[test]
fn portable_launcher_refuses_managed_actions_and_control_overrides_before_discovery() {
    for args in [
        [
            "--portable-launch",
            "open",
            "--service-runtime-dir",
            "/other",
        ]
        .as_slice(),
        [
            "--portable-launch",
            "service",
            "stop",
            "--service-runtime-dir",
            "/other",
        ]
        .as_slice(),
        ["--portable-launch", "service", "uninstall", "--yes"].as_slice(),
        [
            "--portable-launch",
            "folder",
            "add",
            "/other",
            "--name",
            "Other",
        ]
        .as_slice(),
        // These look into a client's folder and into an installation's records.
        ["--portable-launch", "skills", "list", "--client", "codex"].as_slice(),
        ["--portable-launch", "skills", "install", "codex", "--all"].as_slice(),
    ] {
        let (code, stdout, _) =
            run_line_with_discovery(args, || panic!("portable CLI used managed discovery"));
        assert_eq!(code, ExitClass::Usage.code(), "{args:?}");
        assert!(stdout.is_empty(), "{args:?}");
    }
}

/// The skills are part of the program, so a portable copy shows them without
/// its package storage, a service or an installation.
#[test]
fn a_portable_copy_shows_the_skills_that_it_carries() {
    for (args, member) in [
        (&["skills", "list"][..], "skills"),
        (&["skills", "show", "airk-review"], "skill"),
        (&["skills", "guide", "other"], "instructions"),
    ] {
        let portable = [&["--portable-launch"], args, &["--json"]].concat();
        let (code, stdout, stderr) =
            run_line_with_discovery(&portable, || panic!("portable CLI used managed discovery"));
        assert_eq!((code, stderr.as_str()), (0, ""), "{args:?}");
        let shown = document(&stdout);
        assert!(!shown["data"][member].is_null(), "{shown}");
        let installed = run_line_with_discovery(&portable[1..], || panic!("discovery"));
        assert_eq!(stdout, installed.1);
    }
}

/// The repair would change the installed AIRK of this account, which an
/// explicit service directory does not name.
#[test]
fn an_explicit_service_directory_repairs_no_installation() {
    let directory = tempfile::tempdir().unwrap();
    let control = directory.path().to_str().unwrap();
    let explicit = ["--service-runtime-dir", control, "service", "repair"];
    let repair = ["--installer", "absent-installer.exe", "--yes"];
    for asked in [&[][..], &repair] {
        let args = [&explicit[..], asked, &["--json"]].concat();
        let (code, stdout, stderr) =
            run_line_with_discovery(&args, || panic!("an explicit target used discovery"));
        assert_eq!((code, stderr.as_str()), (1, ""), "{args:?}");
        assert_eq!(
            document(&stdout)["error"],
            serde_json::json!({
                "code": "repair_not_started", "retryable": false,
                "message": "Only an installed AIRK can be repaired. Run the command without an explicit service directory.",
            })
        );
    }
}

#[test]
fn a_portable_copy_refuses_a_repair_and_names_the_way_out() {
    for args in [
        &["--portable-launch", "service", "repair", "--json"][..],
        &[
            "--portable-launch",
            "service",
            "repair",
            "--installer",
            "airk-installer.exe",
            "--json",
        ],
    ] {
        let (code, stdout, stderr) =
            run_line_with_discovery(args, || panic!("portable CLI used managed discovery"));
        assert_eq!((code, stderr.as_str()), (1, ""), "{args:?}");
        assert_eq!(
            document(&stdout),
            serde_json::json!({
                "schema": "airk.cli/1", "ok": false, "command": "service repair",
                "error": {
                    "code": "repair_not_started", "retryable": false,
                    "message": "A portable copy has no repair. Extract its ZIP again.",
                },
            })
        );
    }
}

#[test]
fn retired_portable_setup_commands_are_refused() {
    for args in [
        [
            "airk",
            "service",
            "setup",
            "--portable",
            "--program",
            "/private/package",
        ]
        .as_slice(),
        [
            "airk",
            "service",
            "setup",
            "--resume",
            "/private/original.json",
        ]
        .as_slice(),
    ] {
        assert!(Cli::try_parse_from(args).is_err(), "{args:?}");
    }
}

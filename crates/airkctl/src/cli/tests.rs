// SPDX-License-Identifier: Apache-2.0
use super::*;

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
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Json,
        io: &mut io,
    };
    let pointer = managed.pointer.clone();
    let attempts = std::rc::Rc::new(std::cell::Cell::new(0));
    let observed = attempts.clone();
    let code = install::with_fixture_discovery(
        move || {
            observed.set(observed.get() + 1);
            install::read(&pointer, accept)
        },
        || {
            let probe = crate::service::request(&control, ControlMethod::Health, VERSION);
            let Err(line) = probe else {
                panic!("the portable control endpoint is missing");
            };
            assert_eq!(line.class, ExitClass::ServiceMissing);
            open_at(
                &mut cx,
                &control,
                None,
                None,
                AdminPage {
                    page: None,
                    for_folder: None,
                    show_index: None,
                },
            )
        },
    );
    assert_eq!(code, 3);
    let error: Value = serde_json::from_slice(&stderr)?;
    assert_eq!(error["code"], "service_unavailable");
    assert!(stdout.is_empty());
    assert_eq!(attempts.get(), 0);
    assert!(control.read_dir()?.next().is_none());
    assert!(!managed_control.exists());
    assert_eq!(std::fs::read(verified.airk)?, service_bytes);
    assert_eq!(std::fs::read(managed.pointer)?, pointer_bytes);
    Ok(())
}

#[test]
fn trim_folder_add_parses_preview_without_implying_approval() {
    let parsed = Cli::try_parse_from(["airk", "folder", "add", "Project Files", "--name", "Work"])
        .expect("folder preview arguments");
    assert!(matches!(
        parsed.command,
        Command::Folder {
            action: library::FolderCommand::Add { path, name, watch, .. },
        } if path == Path::new("Project Files") && name == "Work" && watch == "off"
    ));

    for args in [
        vec!["folder", "add", ".", "--name", "Work", "--yes"],
        vec!["folder", "add", ".", "--name", "Work", "--watch", "maybe"],
        vec![
            "folder",
            "add",
            ".",
            "--name",
            "Work",
            "--root",
            "Elsewhere",
        ],
        vec!["folder", "approve"],
        vec!["folder", "receipt"],
    ] {
        let (code, stdout, _) = run_line(&args);
        assert_eq!(code, ExitClass::Usage.code(), "{args:?}");
        assert!(stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn trim_index_refresh_requires_one_explicit_whole_index() {
    let parsed = Cli::try_parse_from(["airk", "index", "refresh", "--index", "Project Files"])
        .expect("one index is a valid refresh target");
    assert!(matches!(
        parsed.command,
        Command::Index {
            action: Some(crate::workbench::IndexCommand::Refresh { index }),
            ..
        } if index == "Project Files"
    ));
    for args in [
        vec!["index", "refresh"],
        vec!["index", "refresh", "--index", ""],
        vec!["index", "refresh", "--set", "Payouts"],
        vec!["index", "refresh", "--index", "Work", "--index", "Another"],
    ] {
        let (code, stdout, _) = run_line(&args);
        assert_eq!(code, ExitClass::Usage.code(), "{args:?}");
        assert!(stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn trim_doctor_reports_absent_installation_without_auto_start() {
    let (doctor_code, doctor_json, doctor_error) = run_line(&["doctor", "--output", "json"]);
    let (status_code, status_json, status_error) =
        run_line(&["service", "status", "--output", "json"]);
    assert_eq!(doctor_code, 0);
    assert_eq!(
        (doctor_code, doctor_json, doctor_error),
        (status_code, status_json, status_error)
    );
}

#[test]
fn trim_doctor_and_refresh_keep_missing_explicit_target_isolated() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let control = directory.path().join("absent-control");
    let explicit = [
        "--output",
        "json",
        "--service-runtime-dir",
        control.to_str().unwrap(),
    ];
    let run_explicit = |args: &[&str]| {
        online_admission::with_probe(
            |_| panic!("explicit diagnostic or refresh must not use automatic admission"),
            || {
                run_line_with_discovery(&[explicit.as_slice(), args].concat(), || {
                    panic!("explicit target must not discover the installed pair")
                })
            },
        )
    };
    let (code, stdout, stderr) = run_explicit(&["doctor"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let status: Value = serde_json::from_str(&stdout)?;
    assert_eq!(status["installation"]["state"], "unverified");
    assert_eq!(status["service"]["state"], "not_running");

    for args in [
        ["doctor", "--index", "Fixture"].as_slice(),
        ["index", "refresh", "--index", "Fixture"].as_slice(),
    ] {
        let (code, stdout, stderr) = run_explicit(args);
        assert_ne!(code, 0, "{args:?}");
        assert!(stdout.is_empty(), "{args:?}");
        assert_eq!(
            serde_json::from_str::<Value>(&stderr)?["code"],
            "service_unavailable"
        );
    }
    assert!(!control.exists());
    Ok(())
}

#[test]
fn trim_doctor_owner_status_selects_only_the_resolved_project_free_index() -> anyhow::Result<()> {
    use airk_core::{
        identity::Incarnation,
        index_catalog::{CatalogRevision, IndexId, QueryProjectId},
        service::WindowScopeSelection,
    };

    let id: IndexId = "idx_05050505050505050505050505050505".parse()?;
    let project: QueryProjectId = "prj_07070707070707070707070707070707".parse()?;
    let mut selection = Selection {
        control: Some(PathBuf::from("private-control")),
        project: None,
        catalog_project: None,
        root: PathBuf::from("separate-folder"),
        root_explicit: false,
        data_dir: None,
        collection: String::new(),
        collection_explicit: false,
        service: Default::default(),
    };
    let mut grant = WindowScopeSelection {
        namespace: Incarnation::from_bytes([2; 16]),
        expected_catalog_revision: CatalogRevision::INITIAL,
        index_ids: vec![id],
        project_ids: vec![],
    };
    assert!(matches!(
        doctor_owner_status_selection(&selection, &grant),
        Some(ToolSelection::Open { index_ids, index_set_ids, workspace: None })
            if index_ids == ["idx_05050505050505050505050505050505"] && index_set_ids.is_empty()
    ));

    selection.project = Some(ProjectBinding::from_bytes([3; 32]));
    assert!(doctor_owner_status_selection(&selection, &grant).is_none());
    selection.project = None;
    selection.catalog_project = Some(project);
    assert!(doctor_owner_status_selection(&selection, &grant).is_none());
    selection.catalog_project = None;
    selection.data_dir = Some(PathBuf::from("other-storage"));
    assert!(doctor_owner_status_selection(&selection, &grant).is_none());
    selection.data_dir = None;
    selection.root_explicit = true;
    assert!(doctor_owner_status_selection(&selection, &grant).is_none());
    selection.root_explicit = false;

    grant.project_ids.push(project);
    assert!(doctor_owner_status_selection(&selection, &grant).is_none());
    grant.project_ids.clear();
    grant
        .index_ids
        .push("idx_09090909090909090909090909090909".parse()?);
    assert!(doctor_owner_status_selection(&selection, &grant).is_none());
    Ok(())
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
fn configuration_inspection_preserves_typed_native_refusals() {
    for (code, class, retryable) in [
        ("registry_busy", ExitClass::Refused, true),
        (
            "registry_response_unknown_retry_with_key",
            ExitClass::OutcomeUnknown,
            false,
        ),
    ] {
        let line = configuration_inspection_job(ControlResponse::Failure { code: code.into() })
            .expect_err("an unconfirmed inspection must stop before configuration");
        assert_eq!(line.class, class);
        assert_eq!(line.code, code);
        assert_eq!(line.retryable, retryable);
        assert_eq!(
            line.native,
            Some(serde_json::json!({ "status": "failure", "code": code }))
        );
    }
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
fn missing_registration_guidance_distinguishes_an_explicit_read() {
    let mut selection = Selection {
        control: None,
        project: None,
        catalog_project: None,
        root: PathBuf::from("."),
        root_explicit: false,
        data_dir: None,
        collection: "default".into(),
        collection_explicit: false,
        service: Default::default(),
    };
    assert_eq!(
        missing_registration_message(&selection, Some("airk_read_file")),
        "Select the evidence scope with --index, --set or --workspace. A service registration alone does not select indexed evidence."
    );
    selection.collection_explicit = true;
    assert_eq!(
        missing_registration_message(&selection, Some("airk_read_file")),
        "project is not registered with this service; review registration before indexing or connecting"
    );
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
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let mut line = vec![OsString::from("airk")];
    line.extend(arguments.iter().map(OsString::from));
    // Parser/output unit fixtures never discover or start the user's real
    // installation. Install-reader and admission suites retain those proofs.
    let code = crate::install::with_fixture_discovery(discover, || run(line, &mut io));
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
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
        window: None,
    };
    let mut cx = Context {
        output: Output::Json,
        io: &mut io,
    };
    let value = serde_json::json!({"started": true, "receipt": r"C:\private\receipt.json"});
    assert_eq!(report_uninstall(&mut cx, &value), 0);
    assert_eq!(serde_json::from_slice::<Value>(&stdout).unwrap(), value);
    let text = String::from_utf8(stderr).unwrap();
    assert!(text.contains(r"C:\private\receipt.json"), "{text}");
    assert!(text.contains("If the receipt does not appear"), "{text}");
    assert!(text.contains("run the AIRK uninstaller again"), "{text}");
}

#[test]
fn invalid_page_argument_lists_valid_choices_in_text_and_json() {
    // Named page arguments share Clap's finite-choice parser.
    let (code, _, text) = run_line(&["open", "--page", "no-such-page"]);
    assert_eq!(code, ExitClass::Usage.code());
    assert!(
        text.contains("no-such-page") && text.contains("Choose one of"),
        "{text}"
    );
    assert!(
        text.contains("overview") && text.contains("index-library"),
        "{text}"
    );
    let (_, _, json_error) = run_line(&["--output", "json", "open", "--page", "other-invalid"]);
    let value: serde_json::Value = serde_json::from_str(&json_error).unwrap();
    let message = value["message"].as_str().unwrap();
    assert!(
        message.contains("other-invalid") && message.contains("Choose one of"),
        "{message}"
    );
}

#[test]
fn tools_read_work_with_legacy_binding_names_working_scope_selectors() {
    let binding = "ab".repeat(32);
    for arguments in [
        vec!["tools", "call", "read_work"],
        vec!["--service-project", &binding, "tools", "call", "read_work"],
    ] {
        let (_, _, message) = run_line(&arguments);
        assert!(
            message.contains("--index")
                && message.contains("--set")
                && message.contains("--workspace"),
            "{message}"
        );
    }
}

#[test]
fn full_index_rebuild_guidance_is_conditioned_on_rebuild_required() {
    let (code, _, message) = run_line(&["index", "--full"]);
    assert_eq!(code, ExitClass::Usage.code());
    assert!(
        message.contains("If the index shows Rebuild required"),
        "{message}"
    );
    assert!(
        message.contains("run `airk index` for a normal update"),
        "{message}"
    );
}

#[test]
fn missing_tool_arguments_file_names_its_path_and_flag() {
    let (_, _, text) = run_line(&[
        "tools",
        "call",
        "read_work",
        "--args-file",
        "missing-fictional-input.json",
    ]);
    assert!(
        text.contains("--args-file") && text.contains("missing-fictional-input.json"),
        "{text}"
    );
}

#[cfg(windows)]
#[tokio::test]
async fn reversed_indexed_line_range_names_both_arguments_and_keeps_native_result()
-> anyhow::Result<()> {
    use airk_core::service::ControlRequest;
    use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
    use serde_json::json;
    let scratch = tempfile::tempdir()?;
    let control = scratch.path().join("control");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let invalid = json!({"isError":true,"structuredContent":{"error":{
        "code":"invalid_native_arguments","query_submitted":false
    }}});
    for legacy in [true, false] {
        let control = control.clone();
        let client = tokio::task::spawn_blocking(move || {
            let mut stdin = std::io::empty();
            let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
            let mut io = Io {
                read_attempt: None,
                stdin: &mut stdin,
                stdout: &mut stdout,
                stderr: &mut stderr,
                full_responses: false,
                window: None,
            };
            let mut cx = Context {
                output: Output::Json,
                io: &mut io,
            };
            let code = call_resolved_at(
                &mut cx,
                ServiceControl::explicit(control),
                ToolSelection::Open {
                    index_ids: vec!["idx_22222222222222222222222222222222".parse().unwrap()],
                    index_set_ids: Vec::new(),
                    workspace: None,
                },
                "read_indexed_range".into(),
                json!({"path":"fictional.md","start_line":9,"end_line":2})
                    .as_object()
                    .unwrap()
                    .clone(),
                if legacy {
                    ReadProjection::Legacy
                } else {
                    ReadProjection::Workbench
                },
                None,
            );
            (code, stdout, stderr)
        });
        let mut stream = listener.accept().await?;
        let wait = std::time::Duration::from_secs(4);
        let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
        let ControlMethod::ToolsCall { arguments, .. } = request.method else {
            panic!("expected a CLI tool read");
        };
        assert_eq!(arguments["start_line"], 9);
        assert_eq!(arguments["end_line"], 2);
        write_message(
            &mut stream,
            &ControlResponse::ToolResult {
                result: invalid.clone(),
            },
            wait,
        )
        .await?;
        let (code, stdout, stderr) = client.await?;
        assert_eq!(code, ExitClass::Refused.code());
        assert_eq!(serde_json::from_slice::<Value>(&stdout)?, invalid);
        let error: Value = serde_json::from_slice(&stderr)?;
        assert_eq!(error["code"], "invalid_native_arguments");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("start_line (9)") && message.contains("end_line (2)"),
            "{message}"
        );
    }
    Ok(())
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
    let (code, stdout, _) = run_line(&["--output", "json", "version"]);
    assert_eq!(code, 0);
    let document: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        document["capabilities"],
        serde_json::json!([
            "session/2",
            "events/1",
            "journal/1",
            "tools/1",
            "agents/1",
            "agents-launch/1",
            "agents-verify/1",
            "agents-entry-remove/1",
            "agents-manual/1",
            "admin-launch/1",
            "window-scope/1",
            "admin-management/1"
        ])
    );
}

#[test]
fn exact_entry_raw_argument_bound_and_conflicts_are_checked_before_discovery() {
    let selector = r#"{"agent":"claude","scope":"project","file":"/fixture/.mcp.json","containerPath":["mcpServers"],"serverKey":"airk","transport":"stdio","status":"stdio_retired"}"#;
    let at_limit = format!(
        "{selector}{}",
        " ".repeat(crate::contract::MAX_INVOKE_ARG_BYTES - selector.len())
    );
    assert!(parse_agent_entry(&at_limit).is_ok());
    assert!(parse_agent_entry(&(at_limit + " ")).is_err());
    for args in [
        vec!["agents", "remove", "--entry", "{}"],
        vec!["agents", "remove", "--entry"],
        vec![
            "agents",
            "remove",
            "--entry",
            selector,
            "--connection-id",
            "11111111111111111111111111111111",
        ],
    ] {
        let (code, stdout, _) = run_line(&args);
        assert_eq!(code, 2, "{args:?}");
        assert!(stdout.is_empty());
    }
}

#[test]
fn unserved_commands_and_argument_errors_keep_their_classes() {
    for unserved in [
        &["explorer", "templates"][..],
        // `service login` is served since U101; another unknown subcommand.
        &["library", "export"],
    ] {
        let (code, _, stderr) = run_line(unserved);
        assert_eq!(code, 5, "{unserved:?}");
        assert!(stderr.contains("not served"), "{unserved:?}: {stderr}");
    }
    for invalid in [
        &[][..],
        &["search"],
        &["tools", "list", "--bogus"],
        &["--output", "yaml", "version"],
    ] {
        assert_eq!(run_line(invalid).0, 2, "{invalid:?}");
    }
    let (code, _, stderr) = run_line(&["--output", "json", "search"]);
    assert_eq!(code, 2);
    let line: Value = serde_json::from_str(stderr.trim()).unwrap();
    assert_eq!(
        (line["class"].as_str(), line["code"].as_str()),
        (Some("usage"), Some("usage"))
    );
    assert_eq!(
        run_line(&[
            "tools",
            "call",
            "x",
            "--args",
            "[1]",
            "--service-runtime-dir",
            "."
        ])
        .2,
        "airk: MCP arguments must be a JSON object\n"
    );
}

#[test]
fn a_missing_installation_or_service_exits_three() {
    // run_line injects NotFound through the existing thread-local discovery
    // seam, so both branches run even on an installed development host.
    let (code, _, stderr) = run_line(&["tools", "list"]);
    assert_eq!(code, 3);
    assert!(stderr.contains("--service-runtime-dir"), "{stderr}");
    let fixture = tempfile::tempdir().unwrap();
    let missing = fixture.path().join("absent-control");
    assert!(!missing.exists());
    let (code, _, stderr) = run_line(&[
        "--output",
        "json",
        "tools",
        "list",
        "--service-runtime-dir",
        missing.to_str().unwrap(),
    ]);
    assert_eq!(code, 3);
    let line: Value = serde_json::from_str(stderr.trim()).unwrap();
    assert_eq!(line["code"], "service_unavailable");
    assert_eq!(line["retryable"], true);
}

#[test]
fn cutover_uses_one_settings_tree_and_one_registration_flag() {
    for retired in [
        &["usage", "set", "--mode", "off"][..],
        &["agents", "settings"],
        &["agents", "settings-apply"],
        &["agents", "record-disclosure"],
    ] {
        assert!(
            Cli::try_parse_from(std::iter::once("airk").chain(retired.iter().copied())).is_err()
        );
    }
    let binding = "ab".repeat(32);
    for command in [
        vec![
            "service",
            "prepare-configuration",
            "--runtime-dir",
            "fixture",
        ],
        vec!["service", "prepare-storage", "--runtime-dir", "fixture"],
        vec![
            "service",
            "requests",
            "prepare-configuration",
            "--file",
            "draft.json",
        ],
        vec!["service", "requests", "prepare"],
    ] {
        let argv = std::iter::once("airk").chain(command).collect::<Vec<_>>();
        let good = Cli::try_parse_from(argv.iter().copied().chain(["--service-project", &binding]))
            .unwrap();
        assert_eq!(good.service_project.unwrap().to_string(), binding);
        assert!(Cli::try_parse_from(argv.into_iter().chain(["--project", &binding])).is_err());
    }
}

#[test]
fn catalog_project_and_service_binding_have_distinct_syntax() {
    let binding = "ab".repeat(32);
    let project = "prj_11111111111111111111111111111111";
    let parsed = Cli::try_parse_from([
        "airk",
        "--service-project",
        &binding,
        "parse",
        "q",
        "--project",
        project,
    ])
    .unwrap();
    assert!(parsed.service_project.is_some());
    assert!(parsed.project.is_some());
    let (code, _, stderr) = run_line(&["parse", "q", "--project", &binding]);
    assert_eq!(code, ExitClass::Usage.code());
    assert!(stderr.contains("--project"), "{stderr}");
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
    assert!(catalog.contains_key("agents connect"));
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
        "# AIRK CLI reference\n\n<!-- Generated from the client parser by `cargo test -p airkctl --lib cli_reference`; do not edit. Set AIRK_WRITE_CLI_REFERENCE=1 to regenerate. -->\n\nEvery public `airk` command and subcommand, exactly as `airk <command> --help` prints it. For concepts and workflows, see [Running AIRK headless](headless-cli.md) and [the CLI guide](cli.md).\n\nFor combined reads, `members[].allocation.deadline_ms` is the member’s share of execution time. AIRK divides the time among indexes with a positive count and byte allowance, in index ID order. An index with no count or bytes gets zero time. The original request deadline still bounds every member.\n\n## Contents\n\n",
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

/// U104: `library set-create --index` checks its indexes before any request.
#[test]
fn set_create_indexes_are_checked_before_the_service() {
    online_admission::with_probe(
        |_| panic!("invalid or repeated index must not probe or start a service"),
        || {
            let missing = std::env::temp_dir().join("airkctl-no-such-control-root");
            let missing = missing.to_str().unwrap();
            let (code, _, stderr) = run_line(&[
                "library",
                "set-create",
                "--name",
                "Docs",
                "--index",
                "not-an-index",
                "--runtime-dir",
                missing,
            ]);
            assert_eq!(
                (code, stderr.as_str()),
                (2, "airk: invalid --index: not-an-index\n")
            );
            let index = "idx_01010101010101010101010101010101";
            let (code, _, stderr) = run_line(&[
                "library",
                "set-create",
                "--name",
                "Docs",
                "--index",
                index,
                "--index",
                index,
                "--runtime-dir",
                missing,
            ]);
            assert_eq!(
                (code, stderr.as_str()),
                (
                    2,
                    "airk: --index idx_01010101010101010101010101010101 is named twice\n"
                )
            );
        },
    );
}

/// U105: open read, connection and description arguments are checked before
/// the service.
#[test]
fn open_agent_arguments_are_checked_before_the_service() {
    let missing = std::env::temp_dir().join("airkctl-no-such-control-root");
    let missing = missing.to_str().unwrap();
    let project = "ab".repeat(32);
    let (code, _, stderr) = run_line(&[
        "--service-project",
        &project,
        "--service-runtime-dir",
        missing,
        "tools",
        "call",
        "search",
        "--index",
        "docs",
    ]);
    assert_eq!(
        (code, stderr.as_str()),
        (
            2,
            "airk: --index, --set and --workspace cannot be combined with a project selection\n"
        )
    );
    let mut too_many = vec!["--service-runtime-dir", missing, "tools", "call", "search"];
    let names: Vec<String> = (0..33).map(|n| format!("index{n}")).collect();
    for name in &names {
        too_many.extend(["--index", name.as_str()]);
    }
    assert_eq!(run_line(&too_many).0, 2);
    let connection = "1c".repeat(16);
    for invalid in [
        // U110: `connect` needs neither --connection-id nor --open, but never both.
        &[
            "agents",
            "connect",
            "--client",
            "codex",
            "--open",
            "--connection-id",
            &connection,
        ][..],
        &["library", "describe", "--text", "x"],
        &[
            "library",
            "describe",
            "--index",
            "idx_01010101010101010101010101010101",
            "--text",
            "x",
            "--clear",
        ],
    ] {
        assert_eq!(run_line(invalid).0, 2, "{invalid:?}");
    }
    // Local trust plan B: the connection commands and `--connection` are gone.
    // A removed subcommand is not served (exit 5); a removed argument of a
    // served command is a usage error (exit 2). Neither reaches the service.
    for removed in [
        &[
            "agents",
            "default",
            "--connection-id",
            &connection,
            "--clear",
        ][..],
        &["agents", "info", "--connection-id", &connection],
        &[
            "agents",
            "credential",
            "--connection-id",
            &connection,
            "--format",
            "header-json",
        ],
        &["agents", "revoke", "--connection-id", &connection],
        &["agents", "verify", "--connection-id", &connection],
        &[
            "agents",
            "launch",
            "--client",
            "codex",
            "--connection-id",
            &connection,
        ],
        &["agents", "list", "--connection-id", &connection],
        &[
            "tools",
            "call",
            "search",
            "--index",
            "docs",
            "--connection",
            &connection,
        ],
        &["tools", "list", "--connection", &connection],
    ] {
        let (code, _, stderr) = run_line(removed);
        assert!(matches!(code, 2 | 5), "{removed:?}: {code}");
        assert!(!stderr.is_empty(), "{removed:?}");
    }
}

/// U110: the extension's `connectArgv` and `scopeDefaultArgv` shapes parse;
/// connect names no connection.
#[test]
fn u110_connect_and_scope_default_arguments_parse() {
    for args in [
        &[
            "airk",
            "agents",
            "connect",
            "--client",
            "codex",
            "--project-folder",
            "/work/app",
        ][..],
        &[
            "airk",
            "scope",
            "default",
            "--workspace",
            "/work/app",
            "--workspace",
            "/work/docs",
            "--index",
            "docs",
            "--set",
            "prj_34343434343434343434343434343434",
        ],
        &["airk", "scope", "default", "--workspace", "/work/app"],
        &["airk", "scope", "defaults"],
    ] {
        assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
    }
    assert!(Cli::try_parse_from(["airk", "scope", "default"]).is_err());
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
            "--runtime-dir",
            "/other",
        ]
        .as_slice(),
        ["--portable-launch", "service", "uninstall", "--yes"].as_slice(),
        [
            "--portable-launch",
            "folder",
            "approve",
            "--draft-file",
            "/other",
        ]
        .as_slice(),
    ] {
        let (code, stdout, _) =
            run_line_with_discovery(args, || panic!("portable CLI used managed discovery"));
        assert_eq!(code, ExitClass::Usage.code(), "{args:?}");
        assert!(stdout.is_empty(), "{args:?}");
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

#[test]
fn manual_setup_command_accepts_every_supported_client_and_scope_without_edit_flags() {
    for client in ["claude", "codex", "vscode"] {
        for user in [false, true] {
            let mut arguments = vec![
                "airk",
                "agents",
                "manual",
                "--client",
                client,
                "--project-folder",
                "/work/app",
            ];
            if user {
                arguments.push("--user");
            }
            assert!(Cli::try_parse_from(&arguments).is_ok(), "{arguments:?}");
        }
    }
    assert!(Cli::try_parse_from(["airk", "agents", "manual", "--client", "unknown"]).is_err());
}

#[test]
fn set_create_valid_indexes_keep_the_original_online_admission() {
    let fixture = tempfile::tempdir().unwrap();
    let control = plain(fixture.path().join("control"));
    let expected = control.clone();
    let (code, _, stderr) = online_admission::with_probe(
        move |actual| {
            assert_eq!(actual, expected);
            Err(ErrorLine::new(
                ExitClass::Refused,
                "fixture_admission_refused",
                false,
                "fixture admission refused",
            ))
        },
        || {
            run_line(&[
                "--output",
                "json",
                "library",
                "set-create",
                "--name",
                "Docs",
                "--index",
                "idx_01010101010101010101010101010101",
                "--runtime-dir",
                control.to_str().unwrap(),
            ])
        },
    );
    assert_eq!(code, 1);
    let refusal: Value = serde_json::from_str(stderr.trim()).unwrap();
    assert_eq!(refusal["code"], "fixture_admission_refused");
    assert_eq!(refusal["class"], "refused");
    assert!(
        !control.exists(),
        "refused admission cannot create a control root"
    );
}

#[test]
fn agents_connect_removed_selection_file_is_a_usage_error_before_installation_or_service_admission()
{
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let arguments = [
        "airk",
        "--output",
        "json",
        "agents",
        "connect",
        "--client",
        "claude",
        "--selection-file",
        "missing-selection.json",
        "--project-folder",
        "missing-project",
    ]
    .map(OsString::from)
    .to_vec();
    let code = crate::install::with_fixture_discovery(
        || panic!("retired selection must not discover the user's installation"),
        || {
            online_admission::with_probe(
                |_| panic!("retired selection must not probe or start a service"),
                || run(arguments, &mut io),
            )
        },
    );
    // `--selection-file` was removed with reviewed grants (change-log entry
    // 68 part 3): an unknown argument, refused before any installation or
    // service is touched.
    assert_eq!(code, ExitClass::Usage.code());
    assert!(stdout.is_empty());
    let refusal: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(refusal["class"], "usage");
}

mod library_json {
    use super::{online_admission, run_line};
    use airk_ipc::endpoint::{Listener, endpoint, read_message, write_message};
    use serde_json::{Value, json};
    use std::time::Duration;

    const INDEX: &str = "idx_01010101010101010101010101010101";
    const SET: &str = "prj_02020202020202020202020202020202";
    const SOURCE: &str = "src_03030303030303030303030303030303";

    fn page(items: Vec<Value>, continuation: Value) -> Value {
        json!({
            "status": "catalog_page",
            "page": {"namespace": "04".repeat(16), "revision": 1, "items": items,
                     "continuation": continuation},
            "capabilities": {"maximum_registry_schema": 2, "authority_contract": 1,
                             "policy_contract": 1, "production_activation_enabled": true}
        })
    }

    fn registration() -> Value {
        json!({"binding": "05".repeat(32), "root": "/source", "data_root": "/data",
               "collection": "fixture"})
    }

    fn project(id: &str) -> Value {
        json!({"kind": "project", "value": {"id": id, "name": "Fixture",
               "definition_revision": 1, "scope_revision": 1, "defaults_revision": 1,
               "default_indexes": []}})
    }

    fn index() -> Value {
        json!({"kind": "index", "value": {"id": INDEX, "name": "Fixture",
               "backing": registration(), "definition_revision": 1, "source_revision": 1,
               "policy": null, "tombstone": false, "source_import": "complete"}})
    }

    fn detail(item: Value) -> Value {
        json!({
            "status": "catalog_detail",
            "detail": {"namespace": "04".repeat(16), "revision": 1, "item": item},
            "capabilities": page(vec![], Value::Null)["capabilities"],
        })
    }

    fn epoch() -> Value {
        json!({"status": "request_epoch", "namespace": "04".repeat(16), "epoch": 1})
    }

    async fn exchange(
        arguments: &[&str],
        replies: impl FnMut(&Value) -> Value,
    ) -> anyhow::Result<((u8, String, String), Vec<Value>)> {
        exchange_format("json", arguments, replies).await
    }

    async fn exchange_format(
        output: &str,
        arguments: &[&str],
        replies: impl FnMut(&Value) -> Value,
    ) -> anyhow::Result<((u8, String, String), Vec<Value>)> {
        let control = tempfile::tempdir()?;
        let mut listener = Listener::bind(&endpoint(control.path(), "control")?)?;
        let args = ["--output", output, "--service-runtime-dir"]
            .into_iter()
            .chain([control.path().to_str().unwrap()])
            .chain(arguments.iter().map(|&arg| {
                if arg == "<control>" {
                    control.path().to_str().unwrap()
                } else {
                    arg
                }
            }))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut cli = tokio::task::spawn_blocking(move || {
            let args = args.iter().map(String::as_str).collect::<Vec<_>>();
            online_admission::with_probe(|_| Ok(()), || run_line(&args))
        });
        let wait = Duration::from_secs(10);
        let mut observed = Vec::new();
        let mut replies = replies;
        let result = tokio::time::timeout(wait, async {
            loop {
                let mut stream = tokio::select! {
                    result = &mut cli => break Ok::<_, anyhow::Error>(result?),
                    stream = listener.accept() => stream?,
                };
                let request: Value = read_message(&mut stream, wait).await?.unwrap();
                let reply = replies(&request["method"]);
                write_message(&mut stream, &reply, wait).await?;
                observed.push(reply);
            }
        })
        .await??;
        Ok((result, observed))
    }

    #[tokio::test]
    async fn unknown_registry_reply_gives_watch_and_inspection_recovery_in_text_and_json()
    -> anyhow::Result<()> {
        let draft = tempfile::NamedTempFile::new()?;
        std::fs::write(draft.path(), r#"{"operation":"reset_scan_limits"}"#)?;
        let binding = "05".repeat(32);
        let unknown = json!({"status":"failure","code":"registry_response_unknown_retry_with_key"});
        for format in ["text", "json"] {
            for watch in [true, false] {
                let mut nonce = String::new();
                let mut submits = 0;
                let mut args = vec!["--service-project", &*binding];
                if watch {
                    args.extend(["index", "watch", "on"]);
                } else {
                    args.extend(["configure", "--file", draft.path().to_str().unwrap()]);
                }
                let ((code, stdout, stderr), _) = exchange_format(format, &args, |method| {
                    if let Some(target) = method.get("resolve_project") {
                        assert_eq!(target["target"]["binding"]["project"], binding);
                        return json!({"status":"resolved","registration":registration()});
                    }
                    if method == "request_epoch" {
                        return epoch();
                    }
                    if let Some(prepared) = method.get("client_request_prepare") {
                        assert_eq!(prepared["request"]["enqueue"]["kind"], "inspect");
                        nonce = prepared["key"]["nonce"].as_str().unwrap().to_owned();
                        return json!({"status":"client_request_prepared","nonce":nonce,
                            "project":binding,"kind":"inspect","duplicate":false});
                    }
                    if watch {
                        assert_eq!(
                            method["configure_watch"],
                            json!({"project":binding,"enabled":true})
                        );
                    } else {
                        assert_eq!(method["client_request_submit"]["nonce"], nonce);
                    }
                    submits += 1;
                    unknown.clone()
                })
                .await?;
                assert_eq!(code, 6, "{stderr}");
                assert_eq!(submits, 1, "the CLI redispatched an uncertain mutation");
                let expected_hint = if watch {
                    "airk index watch status with the same scope".to_owned()
                } else {
                    format!("airk service requests --runtime-dir <control> retry {nonce}")
                };
                if format == "json" {
                    let error: Value = serde_json::from_str(&stderr)?;
                    assert_eq!(error["class"], "outcome_unknown");
                    assert_eq!(error["code"], unknown["code"]);
                    assert_eq!(error["retryable"], false);
                    assert_eq!(error["native"], unknown);
                    assert!(error["message"].as_str().unwrap().contains(&expected_hint));
                } else {
                    assert!(stderr.contains(&expected_hint), "{stderr}");
                    assert!(stderr.contains("did not confirm"), "{stderr}");
                }
                if watch {
                    assert_eq!(serde_json::from_str::<Value>(&stdout)?, unknown);
                } else {
                    assert!(stdout.is_empty());
                }
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn usage_busy_poll_waits_on_the_accepted_inspection_without_resubmitting()
    -> anyhow::Result<()> {
        let binding = "05".repeat(32);
        let job = "06".repeat(32);
        for delay in [100, 90_000] {
            let busy = json!({"status":"retry","code":"registry_busy","retry_after_ms":delay});
            let mut nonce = String::new();
            let mut stages = Vec::new();
            let ((code, stdout, stderr), _) = exchange(
                &["--service-project", &binding, "usage", "configure", "--mode", "diagnostic_events"],
                |method| {
                    if method.get("resolve_project").is_some() {
                        return json!({"status":"resolved","registration":registration()});
                    }
                    if method == "request_epoch" {
                        return epoch();
                    }
                    if let Some(prepared) = method.get("client_request_prepare") {
                        assert_eq!(prepared["request"]["enqueue"]["kind"], "inspect");
                        nonce = prepared["key"]["nonce"].as_str().unwrap().to_owned();
                        stages.push("prepare");
                        return json!({"status":"client_request_prepared","nonce":nonce,
                            "project":binding,"kind":"inspect","duplicate":false});
                    }
                    if let Some(submit) = method.get("client_request_submit") {
                        assert_eq!(submit["nonce"], nonce);
                        stages.push("submit");
                        return json!({"status":"job","job":{"id":job,"project":binding,"kind":"inspect",
                            "state":"running","fencing_generation":1,"attempts":1,"outcome":null}});
                    }
                    if let Some(forget) = method.get("client_request_forget") {
                        assert_eq!(forget["nonce"], nonce);
                        stages.push("forget");
                        return json!({"status":"client_request_forgotten","nonce":nonce,"existed":true});
                    }
                    if method.get("prepare_configuration").is_some() {
                        stages.push("prepare configuration");
                        return json!({"status":"configuration_refused","message":"Fixture stops before writing settings."});
                    }
                    assert_eq!(method, &json!({"job":{"id":job}}));
                    if stages.last() == Some(&"poll busy") {
                        stages.push("poll settled");
                        return json!({"status":"job","job":{"id":job,"project":binding,"kind":"inspect",
                            "state":"succeeded","fencing_generation":1,"attempts":1,
                            "outcome":{"state":"succeeded","revision":null}}});
                    }
                    stages.push("poll busy");
                    busy.clone()
                },
            )
            .await?;
            assert!(stdout.is_empty(), "{stdout}");
            let error: Value = serde_json::from_str(&stderr)?;
            if delay == 100 {
                assert_eq!(code, 1);
                assert_eq!(
                    stages,
                    [
                        "prepare",
                        "submit",
                        "forget",
                        "poll busy",
                        "poll settled",
                        "prepare configuration"
                    ]
                );
                assert_eq!(error["message"], "Fixture stops before writing settings.");
            } else {
                assert_eq!(code, 6);
                assert_eq!(stages, ["prepare", "submit", "forget", "poll busy"]);
                assert_eq!(error["class"], "outcome_unknown");
                assert_eq!(error["code"], "service_request_outcome_unknown");
                assert_eq!(error["retryable"], false);
                assert_eq!(error["native"], busy);
                assert_eq!(
                    error["message"],
                    format!(
                        "AIRK accepted inspection job {job}. The requested setting change has not started. Run airk jobs get {job} with the same service runtime directory to check the inspection. When the inspection has finished, run the same command again."
                    )
                );
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn register_admission_busy_has_distinct_text_from_the_usage_observation()
    -> anyhow::Result<()> {
        let binding = "05".repeat(32);
        let mut registers = 0;
        let ((code, _, stderr), _) = exchange_format(
            "text",
            &[
                "--data-dir",
                ".",
                "service",
                "register",
                "--runtime-dir",
                "<control>",
            ],
            |method| {
                if method.get("plan_registration").is_some() {
                    return json!({"status":"registration_plan","registration":registration()});
                }
                assert_eq!(method["register"]["project"]["binding"], binding);
                registers += 1;
                json!({"status":"failure","code":"registry_busy"})
            },
        )
        .await?;
        assert_eq!(code, 1);
        assert_eq!(registers, 1);
        assert_eq!(stderr.trim(), "airk: native request refused: registry_busy");
        Ok(())
    }

    fn fixture_health() -> anyhow::Result<Value> {
        let instance = "03".repeat(16);
        Ok(json!({
            "status": "health",
            "observation": {
                "version": super::VERSION, "protocol": airk_core::service::PROTOCOL_VERSION,
                "instance": instance, "process_id": std::process::id(),
                "user": airk_ipc::endpoint::current_user()?, "uptime_ms": 1,
                "executable_sha256": "01".repeat(32),
                "logs": {"available": false, "dropped_records": 0, "write_failures": 0},
                "policy": {
                    "service": instance, "accepting": true, "projects": 0, "draining_projects": 0,
                    "pending_connections": 0, "allocated": {"concurrent_queries": 0, "response_bytes": 0},
                    "active_queries": 0, "reserved_response_bytes": 0
                }
            }
        }))
    }

    fn assert_recovery_check(
        format: &str,
        code: u8,
        stderr: &str,
        check: &str,
        expected_code: &str,
        native: Option<&Value>,
    ) -> anyhow::Result<()> {
        assert_eq!(code, 6, "{stderr}");
        if format == "json" {
            let error: Value = serde_json::from_str(stderr)?;
            assert_eq!(error["class"], "outcome_unknown");
            assert_eq!(error["code"], expected_code);
            assert_eq!(error["retryable"], false);
            assert_eq!(error.get("native"), native);
            assert!(
                error["message"].as_str().unwrap().contains(check),
                "{error}"
            );
        } else {
            assert!(stderr.contains(check), "{stderr}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn non_journaled_native_mutations_report_read_only_checks_in_text_and_json()
    -> anyhow::Result<()> {
        let binding = "05".repeat(32);
        let id = "06".repeat(32);
        let registry_code = "registry_response_unknown_retry_with_key";
        let unknown = json!({"status":"failure","code":registry_code});
        let health = fixture_health()?;
        let cases = [
            (
                "pause",
                vec!["--service-project", &binding, "index", "pause"],
                "airk index status with the same scope".into(),
                true,
            ),
            (
                "resume",
                vec!["--service-project", &binding, "index", "resume"],
                "airk index status with the same scope".into(),
                true,
            ),
            (
                "watch",
                vec!["--service-project", &binding, "index", "watch", "off"],
                "airk index watch status with the same scope".into(),
                false,
            ),
            (
                "retry",
                vec!["jobs", "retry", &id],
                format!("airk jobs get {id}"),
                true,
            ),
            (
                "cancel",
                vec!["jobs", "cancel", &id],
                format!("airk jobs get {id}"),
                true,
            ),
            (
                "register",
                vec![
                    "--data-dir",
                    ".",
                    "service",
                    "register",
                    "--runtime-dir",
                    "<control>",
                ],
                "airk projects --runtime-dir <control>".into(),
                true,
            ),
            (
                "shutdown",
                vec!["service", "shutdown"],
                "airk service status --runtime-dir <control>".into(),
                false,
            ),
            (
                "stop",
                vec!["service", "stop"],
                "airk service status --runtime-dir <control>".into(),
                false,
            ),
        ];
        for format in ["text", "json"] {
            for (operation, args, check, native_reply) in &cases {
                let mut submits = 0;
                let ((code, stdout, stderr), _) = exchange_format(format, args, |method| {
                    if method == "health" {
                        return health.clone();
                    }
                    if method == "request_epoch" {
                        return epoch();
                    }
                    if method.get("resolve_project").is_some() {
                        return json!({"status":"resolved","registration":registration()});
                    }
                    if method.get("plan_registration").is_some() {
                        return json!({"status":"registration_plan","registration":registration()});
                    }
                    match *operation {
                        "pause" | "resume" => assert_eq!(
                            method["pause"],
                            json!({"project":binding,"paused":*operation == "pause"})
                        ),
                        "retry" | "cancel" => assert_eq!(method[*operation]["id"], id),
                        "watch" => assert_eq!(
                            method["configure_watch"],
                            json!({"project":binding,"enabled":false})
                        ),
                        "register" => assert_eq!(method["register"]["project"]["binding"], binding),
                        "shutdown" => assert_eq!(method, "shutdown"),
                        "stop" => assert_eq!(method["lifecycle"]["action"], "stop"),
                        _ => unreachable!(),
                    }
                    submits += 1;
                    if *native_reply {
                        unknown.clone()
                    } else {
                        // A reply that cannot be decoded follows the same
                        // post-send uncertainty path as a transport error.
                        json!({"status":"lost_reply"})
                    }
                })
                .await?;
                assert_eq!(submits, 1, "{operation} was redispatched");
                let (expected_code, native) = if *native_reply {
                    assert_eq!(serde_json::from_str::<Value>(&stdout)?, unknown);
                    (registry_code, Some(&unknown))
                } else {
                    assert!(stdout.is_empty(), "{stdout}");
                    ("service_request_outcome_unknown", None)
                };
                assert_recovery_check(format, code, &stderr, check, expected_code, native)?;
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn service_register_lost_reply_gives_projects_check_in_text_and_json()
    -> anyhow::Result<()> {
        let binding = "05".repeat(32);
        let check = format!(
            "airk projects --runtime-dir <control> with the same control directory and look for project {binding}"
        );
        let args = [
            "--data-dir",
            ".",
            "service",
            "register",
            "--runtime-dir",
            "<control>",
        ];
        for format in ["text", "json"] {
            let mut registrations = 0;
            let ((code, stdout, stderr), _) = exchange_format(format, &args, |method| {
                if method.get("plan_registration").is_some() {
                    return json!({"status":"registration_plan","registration":registration()});
                }
                assert_eq!(method["register"]["project"]["binding"], binding);
                registrations += 1;
                // The owner received Register, but its reply cannot be decoded.
                json!({"status":"lost_reply"})
            })
            .await?;
            assert_eq!(registrations, 1);
            assert!(stdout.is_empty(), "{stdout}");
            assert_recovery_check(
                format,
                code,
                &stderr,
                &check,
                "service_request_outcome_unknown",
                None,
            )?;
        }
        Ok(())
    }

    #[test]
    fn init_and_restart_report_read_only_checks_in_text_and_json() -> anyhow::Result<()> {
        let native = json!({"status":"failure","code":"registry_response_unknown_retry_with_key"});
        let unknown: super::ControlResponse = serde_json::from_value(native.clone())?;
        let health = serde_json::from_value(fixture_health()?)?;
        let stopped = "03".repeat(16).parse()?;
        for format in ["text", "json"] {
            for (init, check, expected_code, native) in [
                (
                    true,
                    "airk projects",
                    "registry_response_unknown_retry_with_key",
                    Some(&native),
                ),
                (
                    false,
                    "airk service status --runtime-dir <control>",
                    "lifecycle_predecessor_is_still_active",
                    None,
                ),
            ] {
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                let mut io = super::Io {
                    read_attempt: None,
                    stdin: &mut std::io::empty(),
                    stdout: &mut stdout,
                    stderr: &mut stderr,
                    full_responses: false,
                    window: None,
                };
                let mut cx = super::Context {
                    output: if format == "json" {
                        super::Output::Json
                    } else {
                        super::Output::Text
                    },
                    io: &mut io,
                };
                let code = if init {
                    super::print_init_unacknowledged(&mut cx, &unknown)
                } else {
                    super::print_restart_health(&mut cx, &health, stopped)
                };
                assert_recovery_check(
                    format,
                    code,
                    std::str::from_utf8(&stderr)?,
                    check,
                    expected_code,
                    native,
                )?;
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn library_json_setup_apply_keeps_the_full_draft_and_outcome() -> anyhow::Result<()> {
        for outcome_kind in ["applied", "unknown"] {
            let ((code, stdout, stderr), replies) = exchange(
                &["library", "setup", "--name", "Fixture", "--data-dir", ".", "--revision", "1", "--apply"],
                |method| {
                    if method == "request_epoch" {
                        return epoch();
                    }
                    if let Some(selection) = method.get("catalog_index_setup_draft") {
                        let request = json!({"caller": "06".repeat(16),
                            "key": selection["selection"]["key"], "expected_catalog_revision": 1,
                            "name": "Fixture", "registration": registration(), "sources": [{
                                "canonical_path": "/source", "aliases": [], "owner": true
                            }], "setup_watch": true
                        });
                        return json!({"status": "catalog_index_setup_draft", "request_digest": "07".repeat(32),
                            "draft": {"schema": 1, "request": request, "storage_action": "create_missing_leaf",
                                      "review_digest": "08".repeat(32)}});
                    }
                    let draft = &method["catalog_index_setup_apply"]["draft"];
                    assert_eq!(draft["review_digest"], "08".repeat(32));
                    let request = &draft["request"];
                    if outcome_kind == "unknown" {
                        return json!({"status": "catalog_outcome_unknown",
                                      "code": "catalog_index_setup_outcome_unknown",
                                      "caller": request["caller"], "key": request["key"],
                                      "request_digest": "07".repeat(32)});
                    }
                    json!({"status": "catalog_index_setup_applied", "receipt": {
                        "schema": 1, "operation_id": "09".repeat(16), "request": request,
                        "request_digest": "07".repeat(32), "index_id": INDEX, "source_ids": [SOURCE],
                        "stage": "reserved", "catalog_revision": 1, "source_revision": 1,
                        "preparation": null, "completion": null
                    }})
                },
            )
            .await?;
            let doc: Value = serde_json::from_str(&stdout)?;
            assert_eq!(
                doc,
                json!({"status": "catalog_index_setup", "draft": replies[1], "outcome": replies[2]})
            );
            if outcome_kind == "unknown" {
                assert_eq!(code, 6);
                let error: Value = serde_json::from_str(&stderr)?;
                assert_eq!(error["native"], doc["outcome"]);
                assert!(
                    error["message"]
                        .as_str()
                        .unwrap()
                        .contains("catalog_index_setup_receipt")
                );
            } else {
                assert_eq!(code, 0, "{stderr}");
                assert!(stderr.is_empty());
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn library_json_catalog_apply_commands_keep_every_step() -> anyhow::Result<()> {
        let cases: &[(&[&str], &[&str], bool)] = &[
            (
                &[
                    "change",
                    "--operation",
                    r#"{"operation":"create_project","id":"prj_02020202020202020202020202020202","name":"Fixture"}"#,
                ],
                &["create_project"],
                false,
            ),
            (
                &["set-create", "--name", "Fixture"],
                &["create_project"],
                false,
            ),
            (
                &["set-create", "--name", "Fixture", "--index", INDEX],
                &["create_project", "set_membership"],
                false,
            ),
            (
                &["set-create", "--name", "Fixture", "--index", INDEX],
                &["set_membership"],
                true,
            ),
            (
                &["set-rename", "--set", SET, "--name", "Updated"],
                &["rename_project"],
                false,
            ),
            (
                &["set-delete", "--set", SET, "--confirm", "Fixture"],
                &["delete_project"],
                false,
            ),
            (
                &["rename", "--index", INDEX, "--name", "Updated"],
                &["rename_index"],
                false,
            ),
            (
                &["retire", "--index", INDEX, "--confirm", "Fixture"],
                &["retire_index"],
                false,
            ),
            (
                &["describe", "--index", INDEX, "--text", "Updated"],
                &["set_index_description"],
                false,
            ),
            (
                &["describe", "--set", SET, "--clear"],
                &["set_project_description"],
                false,
            ),
        ];
        for &(args, expected_ops, reuse) in cases {
            let argv = ["library"]
                .into_iter()
                .chain(args.iter().copied())
                .chain(["--yes"])
                .collect::<Vec<_>>();
            let retirement = expected_ops == ["retire_index"];
            let mut prepared_retirement = None;
            let ((code, stdout, stderr), replies) = exchange(&argv, |method| {
                if method == "request_epoch" {
                    return epoch();
                }
                if let Some(draft) = method.get("catalog_source_mutation_draft") {
                    use airk_core::catalog_management::{CatalogPreview, CatalogRequest};

                    assert!(retirement && prepared_retirement.is_none(), "{method}");
                    let selection = &draft["selection"];
                    let key = &selection["key"];
                    assert_eq!(key["namespace"], "04".repeat(16));
                    assert_eq!(key["epoch"], 1);
                    assert_eq!(selection, &json!({"key": key, "expected_catalog_revision": 1,
                        "index_id": INDEX, "change": {"operation":"retire_index"}}));
                    let operation = json!({"operation":"retire_index", "id":INDEX,
                        "expected_definition_revision":1, "expected_source_revision":1,
                        "reason":{"reason":"explicit"}});
                    let request: CatalogRequest = serde_json::from_value(json!({
                        "caller":"06".repeat(16), "key":key, "expected_catalog_revision":1,
                        "operation":operation
                    })).expect("independent native retirement request");
                    let preview: CatalogPreview = serde_json::from_value(json!({
                        "request_digest":request.identity().unwrap(), "catalog_revision":1,
                        "next_revision":2, "operation":operation, "before":[], "after":[],
                        "authority_fence_required":true, "file_data_changes":true
                    })).expect("independent native retirement preview");
                    let preview_digest = preview.identity().unwrap();
                    prepared_retirement = Some((
                        json!({"request":request, "preview_digest":preview_digest}),
                        preview.request_digest,
                    ));
                    return json!({"status":"catalog_source_mutation_draft", "draft":{
                        "request":request, "preview":preview, "preview_digest":preview_digest
                    }});
                }
                if let Some(request) = method.get("catalog_page") {
                    let items = match request["request"]["kind"].as_str().unwrap() {
                        "sources" => vec![json!({"kind": "source", "value": {"id": SOURCE, "index_id": INDEX,
                                                "canonical_path": "/source", "owner": true, "enabled": true, "aliases": []}})],
                        "projects" if reuse => vec![project(SET)],
                        _ => vec![],
                    };
                    return page(items, Value::Null);
                }
                if let Some(detail_request) = method.get("catalog_detail") {
                    let entity = &detail_request["entity"];
                    return if entity["kind"] == "index" {
                        detail(index())
                    } else {
                        detail(project(entity["id"].as_str().expect("project detail id")))
                    };
                }
                if let Some(preview) = method.get("catalog_preview") {
                    assert!(!retirement, "retirement must use the native source draft: {method}");
                    return json!({"status": "catalog_preview", "preview_digest": "10".repeat(32), "preview": {
                        "request_digest": "11".repeat(32), "catalog_revision": 1, "next_revision": 2,
                        "operation": preview["request"]["operation"], "before": [], "after": [],
                        "authority_fence_required": false, "file_data_changes": false
                    }});
                }
                let apply = method.get("catalog_apply").unwrap_or_else(|| panic!("unexpected native request: {method}"));
                let request = &apply["request"];
                let request_digest = if retirement {
                    let (approved, digest) = prepared_retirement.take().expect("one reviewed retirement");
                    assert_eq!(apply, &approved);
                    json!(digest)
                } else {
                    assert_eq!(apply["preview_digest"], "10".repeat(32));
                    json!("11".repeat(32))
                };
                json!({"status": "catalog_applied", "receipt": {"schema": 1, "operation_id": "12".repeat(16),
                      "caller": request["caller"], "key": request["key"], "request_digest": request_digest,
                      "catalog_revision": 2, "authority_fence_required": retirement}})
            }).await?;
            assert_eq!((code, stderr.as_str()), (0, ""), "{argv:?}");
            let doc: Value = serde_json::from_str(&stdout)?;
            let mut steps = replies
                .into_iter()
                .filter_map(|reply| match reply["status"].as_str() {
                    Some("catalog_preview" | "catalog_applied") => Some(reply),
                    Some("catalog_source_mutation_draft") => Some(json!({"status":"catalog_preview",
                        "preview":reply["draft"]["preview"], "preview_digest":reply["draft"]["preview_digest"]})),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(steps.len(), expected_ops.len() * 2);
            for (step, operation) in steps.iter().step_by(2).zip(expected_ops) {
                assert_eq!(
                    step["preview"]["operation"]["operation"], *operation,
                    "{argv:?}"
                );
            }
            if reuse {
                steps.insert(
                    0,
                    json!({"status": "index_set_reused", "id": SET, "name": "Fixture"}),
                );
            }
            assert_eq!(
                doc,
                json!({"status": "catalog_change", "steps": steps}),
                "{argv:?}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn library_json_list_all_keeps_complete_pages_in_order() -> anyhow::Result<()> {
        let cursor = json!({"kind": "indexes", "namespace": "04".repeat(16), "revision": 1, "index_id": null,
                            "project_id": null, "after": INDEX});
        let ((code, stdout, stderr), replies) = exchange(&["library", "list", "--all"], |method| {
            let request = &method["catalog_page"]["request"];
            if request["after"].is_null() {
                page(vec![index()], cursor.clone())
            } else {
                assert_eq!(request["after"], cursor);
                assert_eq!(request["expected_catalog_revision"], 1);
                page(vec![], Value::Null)
            }
        })
        .await?;
        assert_eq!((code, stderr.as_str()), (0, ""));
        assert_eq!(replies.len(), 2);
        assert_eq!(
            serde_json::from_str::<Value>(&stdout)?,
            json!({"status": "catalog_list", "pages": replies})
        );
        Ok(())
    }
}

#[test]
fn service_logs_refuses_page_sizes_outside_the_native_bound_as_usage() {
    // The native recent page holds 1 to 32 records. 1.8.220 sent 33 to the
    // service and reported `diagnostic_logs_unavailable` for readable logs.
    // clap reads `-1` as an unknown flag; that is also a usage refusal.
    assert!(Cli::try_parse_from(["airk", "service", "logs", "--limit", "-1"]).is_err());
    for limit in ["0", "33", "200", "many"] {
        let error = Cli::try_parse_from(["airk", "service", "logs", "--limit", limit])
            .err()
            .unwrap_or_else(|| panic!("--limit {limit} was accepted"));
        assert_eq!(error.kind(), clap::error::ErrorKind::ValueValidation);
    }
    for limit in ["1", "32"] {
        assert!(Cli::try_parse_from(["airk", "service", "logs", "--limit", limit]).is_ok());
    }
    assert!(Cli::try_parse_from(["airk", "service", "logs"]).is_ok());
}

#[test]
fn a_page_opens_with_one_index_or_one_folder() {
    let open = |options: &[&str]| {
        Cli::try_parse_from(
            ["airk", "open", "--page", "index-library"]
                .iter()
                .chain(options),
        )
        .map(|_| ())
        .map_err(|error| error.kind())
    };
    assert_eq!(open(&["--show-index", "Field Notes"]), Ok(()));
    assert_eq!(open(&["--for-folder", "notes"]), Ok(()));
    assert_eq!(
        open(&["--show-index", "Field Notes", "--for-folder", "notes"]),
        Err(clap::error::ErrorKind::ArgumentConflict)
    );
    assert_eq!(
        Cli::try_parse_from(["airk", "open", "--show-index", "Field Notes"])
            .map(|_| ())
            .map_err(|error| error.kind()),
        Err(clap::error::ErrorKind::MissingRequiredArgument)
    );
}

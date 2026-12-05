// SPDX-License-Identifier: Apache-2.0
use super::*;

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
    for (code, retryable) in [
        ("registry_busy", true),
        ("registry_response_unknown_retry_with_key", false),
    ] {
        let line = configuration_inspection_job(ControlResponse::Failure { code: code.into() })
            .err()
            .expect("an inspection refusal must stop before configuration");
        assert_eq!(line.class, ExitClass::Refused);
        assert_eq!(line.code, code);
        assert_eq!(line.retryable, retryable);
        assert_eq!(
            line.native,
            Some(serde_json::json!({ "status": "failure", "code": code }))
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
    let code = crate::install::with_fixture_discovery(
        || crate::install::Discovery::NotFound,
        || run(line, &mut io),
    );
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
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
            "explorer/1",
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
fn portable_recovery_parser_accepts_only_original_request_not_pid_or_location_overrides() {
    assert!(
        Cli::try_parse_from([
            "airk",
            "service",
            "setup",
            "--resume",
            "/private/original.json"
        ])
        .is_ok()
    );
    for args in [
        vec![
            "airk",
            "service",
            "setup",
            "--resume",
            "/private/original.json",
            "--pid",
            "1234",
        ],
        vec![
            "airk",
            "service",
            "setup",
            "--resume",
            "/private/original.json",
            "--program",
            "/other",
        ],
        vec![
            "airk",
            "service",
            "setup",
            "--resume",
            "/private/original.json",
            "--data",
            "/other",
        ],
    ] {
        assert!(Cli::try_parse_from(args).is_err());
    }
}

#[test]
fn portable_setup_records_explicit_alias_opt_out_only_on_a_fresh_request() {
    let cli = Cli::try_parse_from([
        "airk",
        "service",
        "setup",
        "--portable",
        "--program",
        "/private/program",
        "--skip-path-alias-check",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        Command::Service {
            action: ServiceCommand::Setup {
                skip_path_alias_check: true,
                ..
            }
        }
    ));
    assert!(
        Cli::try_parse_from([
            "airk",
            "service",
            "setup",
            "--resume",
            "/private/original.json",
            "--skip-path-alias-check",
        ])
        .is_err()
    );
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

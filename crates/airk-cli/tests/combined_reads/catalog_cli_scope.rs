// SPDX-License-Identifier: Apache-2.0
//! Actual CLI and service reads with a catalog-only default folder on Windows.

use super::super::*;
use common::i4_fixture::I4Fixture;
use std::os::windows::process::CommandExt;

const CHILD_INSTALL: &str = "AIRK_TEST_CATALOG_CLI_SCOPE_INSTALL";
const TEST: &str = "combined_reads::catalog_cli_scope::catalog_cli_reads_use_the_same_default_root";
const OBSERVATION: &str = "catalog-cli-scope ";
const SCOPE_UNAVAILABLE: &str = "scoped_read_unavailable";
const OK: &str = "ok";

struct Case {
    command: &'static [&'static str],
    indexed: &'static str,
    unindexed: &'static str,
}

impl Case {
    const fn scoped(command: &'static [&'static str]) -> Self {
        Self {
            command,
            indexed: OK,
            unindexed: SCOPE_UNAVAILABLE,
        }
    }

    const fn independent(command: &'static [&'static str], outcome: &'static str) -> Self {
        Self {
            command,
            indexed: outcome,
            unindexed: outcome,
        }
    }
}

// Expected outcomes come from the public CLI and native read contracts. The
// fixture publishes the Markdown and Rust examples in its third catalog index.
const CASES: &[Case] = &[
    Case::scoped(&["search", "--mode", "lexical", "boundaryneedle"]),
    Case::scoped(&["find", "wb_probe"]),
    Case::scoped(&[
        "read",
        "--start-line",
        "1",
        "--end-line",
        "2",
        "api/policy.md",
    ]),
    Case::scoped(&["read-document", "api/policy.md"]),
    Case::scoped(&["context", "api/policy.md", "1"]),
    Case::scoped(&["outline", "api/probe.rs"]),
    Case::scoped(&["symbol", "wb_probe"]),
    Case::scoped(&["refs", "wb_probe"]),
    Case::scoped(&["related", "wb_probe"]),
    Case::scoped(&["info", "api/policy.md"]),
    Case::scoped(&["files", "api"]),
    Case::scoped(&["map"]),
    Case::scoped(&["imports", "api"]),
    Case::scoped(&["facts", "api"]),
    Case::scoped(&["code-facts", "--name", "wb_probe"]),
    Case::scoped(&["relationships", "wb_probe"]),
    Case::scoped(&["parse", "find wb_probe"]),
    Case::scoped(&["tests", "api/probe.rs"]),
    Case::scoped(&["index", "status"]),
    Case::scoped(&["index", "watch", "status"]),
    Case::independent(&["progress"], "project_not_registered"),
    Case::scoped(&["trail"]),
    Case::scoped(&["records", "list"]),
    Case::independent(&["usage", "policy"], "project_not_registered"),
    Case::independent(&["usage", "report"], "project_not_registered"),
    Case::scoped(&[
        "tools",
        "call",
        "airk_read_file",
        "--args",
        r#"{"path":"api/policy.md","start_line":1,"end_line":2}"#,
    ]),
    Case::independent(&["help", "workbench-open-help"], OK),
    Case::independent(&["admin", "url"], OK),
    Case::independent(
        &["open", "--path", "/not-an-airk-admin-route"],
        "admin_launch_refused",
    ),
    Case::independent(&["settings", "show"], OK),
];

fn observe(root: &Path) -> Result<()> {
    ensure!(root.is_absolute(), "private installation path is relative");
    ensure!(
        root.join("install-pointer/current.json").is_file(),
        "private installation missing"
    );
    let discovery = std::sync::Arc::new(I4Fixture::discovery_at(root.to_path_buf()));
    let client = || {
        let mut client = Ctl::new();
        client
            .with_fixture_discovery(discovery.clone())
            .arg("--service-runtime-dir")
            .arg(root.join("state"))
            .arg("--output=json");
        client
    };
    for case in CASES {
        let output = client().args(case.command).output()?;
        let error = serde_json::from_slice::<Value>(&output.stderr).unwrap_or(Value::Null);
        let outcome = if output.status.success() {
            OK
        } else {
            error["code"].as_str().unwrap_or("missing_typed_error")
        };
        let stdout = String::from_utf8(output.stdout)?;
        let proof = if case.command[0] == "admin" {
            let value: Value = serde_json::from_str(&stdout).unwrap_or(Value::Null);
            value["url"].as_str().is_some_and(|url| {
                url.starts_with("http://127.0.0.1:") && url.contains("/admin/spaces/service/")
            })
        } else if matches!(
            case.command[0],
            "read" | "context" | "read-document" | "tools"
        ) {
            stdout.contains("boundaryneedle 2 api") && stdout.contains("Original isolated source.")
        } else if case.command[0] == "help" {
            stdout.contains("Find a guide before setup")
        } else {
            serde_json::from_str::<Value>(&stdout).is_ok()
        };
        let native_failure = if !output.status.success() {
            serde_json::from_str::<Value>(&stdout).ok()
        } else {
            None
        };
        println!(
            "{OBSERVATION}{}",
            json!({"command":case.command,"outcome":outcome,
            "exit":output.status.code(),"proof":proof,"error":error,"native_failure":native_failure})
        );
    }

    // An inferred catalog project must not authorize an unrelated tool.
    let projects = client().args(["tools", "call", "projects"]).output()?;
    assert_eq!(projects.status.code(), Some(1), "{projects:?}");
    assert!(projects.stdout.is_empty(), "{projects:?}");
    let error: Value = serde_json::from_slice(&projects.stderr)?;
    assert_eq!(error["code"], "project_not_registered", "{error}");
    Ok(())
}

fn run_from(cwd: &Path, installation: &I4Fixture) -> Result<Vec<Value>> {
    let output = fixture_child_command(std::env::current_exe()?)
        .creation_flags(0x0800_0000)
        .current_dir(cwd)
        .env(CHILD_INSTALL, &installation.root)
        .args(["--exact", TEST, "--nocapture"])
        .output()?;
    let stdout = String::from_utf8(output.stdout)?;
    ensure!(
        output.status.success(),
        "CLI fixture child: {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Vec<Value> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix(OBSERVATION))
        .map(serde_json::from_str)
        .collect::<serde_json::Result<_>>()?;
    ensure!(
        rows.len() == CASES.len(),
        "incomplete CLI fixture run: {stdout}"
    );
    Ok(rows)
}

#[tokio::test]
async fn catalog_cli_reads_use_the_same_default_root() -> Result<()> {
    if let Some(root) = std::env::var_os(CHILD_INSTALL) {
        return observe(Path::new(&root));
    }
    let fixture = Fixture::without_gte_payload(true, true)?;
    let _service = fixture.start().await?;
    for setting in [
        "tools.related.enabled",
        "tools.map.enabled",
        "tools.coveringTests.enabled",
    ] {
        set_agent_tool(&fixture.control, setting, true).await?;
    }
    let installation = fixture
        .isolated_i4
        .as_ref()
        .context("private I4 installation")?;
    let indexed = Path::new(&fixture.registrations[2].root);
    let unindexed = installation.root.join("tmp");
    let target = airk_core::service::ResolveTarget::Registration {
        root: indexed
            .to_str()
            .context("fixture root is not UTF-8")?
            .to_owned(),
        data_root: installation
            .root
            .join("data")
            .to_str()
            .context("fixture data is not UTF-8")?
            .to_owned(),
        collection: "default".into(),
    };
    let response = airk_cli::service_runtime::request(
        &fixture.control,
        ControlMethod::ResolveProject { target },
    )
    .await?;
    assert!(
        matches!(&response, ControlResponse::Failure { code } if code == "project_not_registered"),
        "{}",
        serde_json::to_string(&response)?
    );
    let observed = [
        run_from(indexed, installation)?,
        run_from(&unindexed, installation)?,
    ];
    let folders = ["indexed", "unindexed"];
    let mut failures = Vec::new();
    for (index, case) in CASES.iter().enumerate() {
        for (folder, (rows, expected)) in observed
            .iter()
            .zip([case.indexed, case.unindexed])
            .enumerate()
        {
            let row = &rows[index];
            let label = folders[folder];
            println!("{label} {row}");
            if row["command"] != json!(case.command)
                || row["outcome"] != expected
                || (expected == OK && row["proof"] != true)
                || (expected == SCOPE_UNAVAILABLE
                    && !row["error"]["message"]
                        .as_str()
                        .is_some_and(|message| message.contains("outside the catalog projects")))
                || (expected == "project_not_registered"
                    && !row["error"]["message"]
                        .as_str()
                        .is_some_and(|message| message.contains("--service-project")))
            {
                failures.push(format!(
                    "{label} {} expected {expected}",
                    case.command.join(" ")
                ));
            }
        }
    }
    ensure!(
        failures.is_empty(),
        "default-root expectations:\n{}",
        failures.join("\n")
    );
    Ok(())
}

#[tokio::test]
async fn catalog_cli_preserves_explicit_legacy_registration() -> Result<()> {
    let fixture = Fixture::without_gte_payload(true, false)?;
    let _service = fixture.start().await?;
    let registration = &fixture.registrations[2];
    let read = [
        "read",
        "--start-line",
        "1",
        "--end-line",
        "2",
        "api/policy.md",
        "--output=json",
    ];
    let output = Ctl::new()
        .arg("--service-runtime-dir")
        .arg(&fixture.control)
        .arg("--root")
        .arg(&registration.root)
        .arg("--data-dir")
        .arg(&registration.data_root)
        .arg("--collection")
        .arg(&registration.collection)
        .args(read)
        .output()?;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let result: Value = serde_json::from_slice(&output.stdout)?;
    // An authority-1 backing registration alone cannot grant catalog evidence.
    assert_eq!(
        result["structuredContent"]["error"]["code"],
        SCOPE_UNAVAILABLE
    );

    let output = Ctl::new()
        .with_fixture_discovery(fixture.discovery())
        .arg("--service-runtime-dir")
        .arg(&fixture.control)
        .arg("--root")
        .arg(&registration.root)
        .args(["--collection", "default"])
        .args(read)
        .output()?;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(error["code"], "project_not_registered");
    assert_eq!(
        error["message"],
        "project is not registered with this service; review registration before indexing or connecting"
    );
    Ok(())
}

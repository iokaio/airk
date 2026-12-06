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
    let fixture = Fixture::prepare_topology_with_gte(
        RuntimeTopology {
            dedicated_is_indexed: true,
            count: 3,
            helper: false,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: true,
            agent_code: true,
        },
        None,
        GtePayload::Absent,
    )?;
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
    let parent_api = Path::new(&fixture.registrations[0].root).join("api");
    assert_scoped_passages(&fixture, &parent_api, 0).await?;
    let feature = parent_api.join("feature");
    fs::create_dir(&feature)?;
    // The api/policy.md hit is a sibling of feature inside the covering atom.
    assert_scoped_passages(&fixture, &feature, 0).await?;
    let parent_private = Path::new(&fixture.registrations[0].root).join("private");
    assert_scope_refusal(&fixture, &parent_private, &[0], "no project membership").await?;
    assert_scope_refusal(&fixture, indexed, &[0, 2], "several indexes").await?;

    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "--root",
            feature.to_str().context("feature path")?,
            "--output=json",
            "scope",
            "resolve",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    let doc: Value = serde_json::from_str(&stdout)?;
    assert_eq!(doc["selection"]["index_ids"], json!([fixture.indexes[0]]));
    let mut projects = [fixture.projects[0], fixture.projects[1]];
    projects.sort();
    assert_eq!(doc["selection"]["project_ids"], json!(projects));

    // Index 1 covers neither of these folders. The Open default wins over
    // both a unique covering index and otherwise ambiguous folder inference.
    let parent = parent_api.parent().context("covering index root")?;
    set_default(&fixture, parent, Some(fixture.indexes[0])).await?;
    set_default(&fixture, &parent_api, Some(fixture.indexes[1])).await?;
    assert_workspace_passages(&fixture, &feature, 1).await?;
    set_default(&fixture, indexed, Some(fixture.indexes[1])).await?;
    assert_workspace_passages(&fixture, indexed, 1).await?;
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "--root",
            feature.to_str().context("feature path")?,
            "--output=json",
            "scope",
            "resolve",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    let doc: Value = serde_json::from_str(&stdout)?;
    assert_eq!(doc["default"]["index_ids"], json!([fixture.indexes[1]]));
    assert!(doc.get("selection").is_none(), "{stdout}");
    assert_snapshot(&fixture, &parent_api).await?;
    set_default(&fixture, indexed, None).await?;
    set_default(&fixture, &parent_api, None).await?;
    set_default(&fixture, parent, None).await?;
    assert_scoped_passages(&fixture, &parent_api, 0).await?;

    // Retiring the outer index leaves the inner folder with exactly one covering index
    // and the whole-source membership used by the record and index controls.
    let outer = fixture.indexes[0].to_string();
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "library",
            "retire",
            "--index",
            &outer,
            "--yes",
            "--confirm",
            "combined0",
            "--output=json",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stdout}\n{stderr}");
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
                    && !row["error"]["message"].as_str().is_some_and(|message| {
                        let entity = match case.command {
                            ["index", "watch", ..] | ["records", ..] => "projects",
                            _ => "indexes",
                        };
                        message.contains(&format!("outside the catalog {entity}"))
                    }))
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

    let delete = json!({
        "operation": "delete_project",
        "id": fixture.projects[2],
        "expected_definition_revision": 1,
        "expected_scope_revision": 1,
        "expected_defaults_revision": 1
    });
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "library",
            "change",
            "--operation",
            &delete.to_string(),
            "--yes",
            "--confirm",
            "Fictional Project 2",
            "--output=json",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "library",
            "retire",
            "--index",
            &fixture.indexes[2].to_string(),
            "--yes",
            "--confirm",
            "combined2",
            "--output=json",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    let changes: Value = serde_json::from_str(&stdout)?;
    assert_eq!(changes["steps"][0]["status"], "catalog_preview");
    assert_eq!(changes["steps"][1]["status"], "catalog_applied");
    Ok(())
}

async fn set_default(fixture: &Fixture, workspace: &Path, index: Option<IndexId>) -> Result<()> {
    let mut args = vec![
        "--output=json",
        "scope",
        "default",
        "--workspace",
        workspace.to_str().context("workspace path")?,
    ];
    let index = index.map(|id| id.to_string());
    if let Some(index) = &index {
        args.extend(["--index", index]);
    }
    let (code, _, stderr) = airkctl_full(fixture, &args).await?;
    assert_eq!(code, 0, "{stderr}");
    Ok(())
}

const PROBE_READS: &[&[&str]] = &[
    &[
        "search",
        "--mode",
        "lexical",
        "--verification",
        "off",
        "boundaryneedle",
    ],
    &[
        "read",
        "--start-line",
        "1",
        "--end-line",
        "2",
        "api/policy.md",
    ],
];

async fn assert_scoped_passages(fixture: &Fixture, folder: &Path, expected: usize) -> Result<()> {
    for command in PROBE_READS {
        let root = folder.to_str().context("scope probe root")?;
        let args = [&["--root", root, "--output=json"][..], command].concat();
        let (code, stdout, stderr) = airkctl_full(fixture, &args).await?;
        assert_eq!(code, 0, "{command:?}: {stdout}\n{stderr}");
        let reply: Value = serde_json::from_str(&stdout)?;
        let body = &reply["structuredContent"];
        assert_eq!(body["schema"], "airk.combined-read/1", "{stdout}");
        assert_eq!(
            body["selection"]["selection"]["owner"], "window",
            "{stdout}"
        );
        assert_eq!(
            body["selection"]["index_ids"],
            json!([fixture.indexes[expected]]),
            "{stdout}"
        );
        assert!(
            stdout.contains(&format!("boundaryneedle {expected} api")),
            "{stdout}"
        );
        for index in [0, 1, 2] {
            if index != expected {
                assert!(
                    !stdout.contains(&format!("boundaryneedle {index} ")),
                    "{stdout}"
                );
            }
        }
        if expected == 0 {
            // Both memberships for index 0 cover only its api subtree.
            assert!(!stdout.contains("boundaryneedle 0 impl"), "{stdout}");
            assert!(!stdout.contains("boundaryneedle 0 private"), "{stdout}");
            assert!(!stdout.contains("boundaryneedle 0 api-other"), "{stdout}");
        }
    }
    Ok(())
}

async fn assert_workspace_passages(
    fixture: &Fixture,
    folder: &Path,
    expected: usize,
) -> Result<()> {
    for command in PROBE_READS {
        let args = [
            &[
                "--root",
                folder.to_str().context("scope probe root")?,
                "--output=json",
            ][..],
            command,
        ]
        .concat();
        let (code, stdout, stderr) = airkctl_full(fixture, &args).await?;
        assert_eq!(code, 0, "{command:?}: {stdout}\n{stderr}");
        let reply: Value = serde_json::from_str(&stdout)?;
        let body = if let Some(body) = reply.get("structuredContent") {
            body.clone()
        } else {
            serde_json::from_str(
                reply["content"][0]["text"]
                    .as_str()
                    .context("missing native body")?,
            )?
        };
        assert_eq!(
            body["read_scope"]["source"], "workspace_default",
            "{stdout}"
        );
        assert_eq!(
            body["read_scope"]["index_ids"],
            json!([fixture.indexes[expected]]),
            "{stdout}"
        );
        assert!(
            stdout.contains(&format!("boundaryneedle {expected} api")),
            "{stdout}"
        );
        for index in [0, 1, 2] {
            if index != expected {
                assert!(
                    !stdout.contains(&format!("boundaryneedle {index} ")),
                    "{stdout}"
                );
            }
        }
    }
    let (code, stdout, stderr) = airkctl_full(
        fixture,
        &[
            "--root",
            folder.to_str().context("Workbench probe root")?,
            "--output=json",
            "find",
            "wb_probe",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    let reply: Value = serde_json::from_str(&stdout)?;
    let body = &reply["structuredContent"];
    assert_eq!(body["schema"], "airk.combined-read/1", "{stdout}");
    assert_eq!(body["selection"]["selection"]["owner"], "agent", "{stdout}");
    assert_eq!(
        body["selection"]["index_ids"],
        json!([fixture.indexes[expected]]),
        "{stdout}"
    );
    Ok(())
}

async fn assert_snapshot(fixture: &Fixture, folder: &Path) -> Result<()> {
    use sha2::{Digest, Sha256};

    let original = fs::read_to_string(folder.join("policy.md"))?;
    let hash = format!("{:x}", Sha256::digest(original.as_bytes()));
    let (code, stdout, stderr) = airkctl_full(
        fixture,
        &[
            "--root",
            folder.to_str().context("citation root")?,
            "citation",
            "snapshot",
            "--known-hash",
            &hash,
            "--path=policy.md",
            "--output",
            "json",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        serde_json::from_str::<Value>(&stdout)?,
        json!({"content": original})
    );

    let link = folder.join("snapshot-link.md");
    fs::hard_link(folder.join("policy.md"), &link)?;
    for (path, hash) in [
        ("policy.md", "00".repeat(32)),
        ("../api/policy.md", hash.clone()),
        ("snapshot-link.md", hash),
    ] {
        let (code, stdout, stderr) = airkctl_full(
            fixture,
            &[
                "--root",
                folder.to_str().context("citation root")?,
                "citation",
                "snapshot",
                "--known-hash",
                &hash,
                &format!("--path={path}"),
                "--output",
                "json",
            ],
        )
        .await?;
        assert_eq!(code, 1, "{stderr}");
        assert!(stdout.is_empty(), "{stdout}");
        let error: airkctl::contract::ErrorLine = serde_json::from_str(&stderr)?;
        assert_eq!(error.code, "citation_snapshot_unavailable", "{stderr}");
    }
    fs::remove_file(link)?;
    Ok(())
}

async fn assert_scope_refusal(
    fixture: &Fixture,
    folder: &Path,
    covering: &[usize],
    reason: &str,
) -> Result<()> {
    for command in PROBE_READS {
        let root = folder.to_str().context("scope probe root")?;
        let args = [&["--root", root, "--output=json"][..], command].concat();
        let (code, stdout, stderr) = airkctl_full(fixture, &args).await?;
        assert_eq!(code, 1, "{command:?}: {stdout}\n{stderr}");
        assert!(stdout.is_empty(), "{stdout}");
        let error: Value = serde_json::from_str(&stderr)?;
        assert_eq!(error["class"], "refused");
        assert_eq!(error["code"], SCOPE_UNAVAILABLE);
        let message = error["message"]
            .as_str()
            .context("missing refusal message")?;
        assert!(message.contains(reason), "{message}");
        for &index in covering {
            // The fixture's public catalog names are combined0, combined1 and combined2.
            let label = format!("\"combined{index}\" ({})", fixture.indexes[index]);
            assert!(message.contains(&label), "{message}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn catalog_cli_ambiguity_keeps_all_covering_index_names_and_ids() -> Result<()> {
    let fixture = Fixture::with_indexes(true, 20)?;
    let folder = &fixture.registrations[0].root;
    let mut expected = Vec::new();
    let mut name_chars = 0;
    {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        let setup = db.unchecked_transaction()?;
        for (number, index) in fixture.indexes.iter().enumerate() {
            let name = format!("Fictional index {number:02} {}", "long-label-".repeat(20));
            assert_eq!(
                setup.execute(
                    "UPDATE index_definitions SET name=?1 WHERE id=?2",
                    params![name, index.to_string()],
                )?,
                1
            );
            if number != 0 {
                let source =
                    SourceRootId::from_identity(Incarnation::from_bytes([100 + number as u8; 16]));
                setup.execute(
                    "INSERT INTO index_sources VALUES(?1,?2,?3,0,1)",
                    params![source.to_string(), index.to_string(), folder],
                )?;
            }
            name_chars += name.chars().count();
            expected.push(json!({"id": index, "name": name}));
        }
        setup.commit()?;
    }
    assert!(name_chars > airkctl::contract::MAX_ERROR_MESSAGE_CHARS);

    let _service = fixture.start().await?;
    for command in PROBE_READS {
        let args = [&["--root", folder.as_str(), "--output=json"][..], command].concat();
        let (code, stdout, stderr) = airkctl_full(&fixture, &args).await?;
        assert_eq!(code, 1, "{command:?}: {stdout}\n{stderr}");
        assert!(stdout.is_empty(), "{stdout}");
        let error: airkctl::contract::ErrorLine = serde_json::from_str(&stderr)?;
        error.validate().map_err(anyhow::Error::msg)?;
        assert_eq!(error.code, SCOPE_UNAVAILABLE);
        assert!(error.message.contains("--output json"), "{error:?}");
        assert_eq!(
            error.native.context("missing ambiguity diagnostic")?,
            json!({"covering_indexes": expected})
        );
    }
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

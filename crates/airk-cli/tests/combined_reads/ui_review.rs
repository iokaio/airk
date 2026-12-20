// SPDX-License-Identifier: Apache-2.0
//! Capture the review surfaces while the test owns the I4 service and its catalog.
use super::super::*;
use common::i4_fixture::I4Fixture;
use std::os::windows::process::CommandExt;

#[test]
#[ignore = "writes requested UI review captures with a disposable Windows I4 install"]
fn capture_ui_review() -> Result<()> {
    let node = std::env::var_os("AIRK_TEST_UI_NODE").context("select the review Node runtime")?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let real_turn = std::env::var("AIRK_VERIFY_REAL_TURN").ok();
    let (install, fixture) = review_fixture_for(None, real_turn.is_some())?;
    let terminal_gate = real_turn.as_deref() == Some("codex-console");
    if terminal_gate {
        seed_terminal_gate(&fixture)?;
    }
    let service = install.start()?;
    let capture = (|| -> Result<()> {
        let installed = service.installation();
        let project = fixture.projects[2];
        let host_controls = std::env::var("AIRK_UI_REVIEW_HOST_CONTROLS").as_deref() == Ok("1");
        let destination = if host_controls {
            format!("/admin/spaces/{project}/workbench/records")
        } else {
            "/admin/spaces/service/manage/index-library".into()
        };
        let entry = airkctl::admin::browser_entry_for_fixture(
            &installed.control,
            env!("CARGO_PKG_VERSION"),
            &destination,
        )
        .map_err(|error| anyhow::anyhow!("Browser launch refused: {}", error.code))?;
        let mut driver = fixture_child_command(node);
        if let Some(agent) = &real_turn {
            ensure!(
                matches!(
                    agent.as_str(),
                    "claude" | "codex" | "copilot" | "codex-console"
                ),
                "invalid real-turn gate agent"
            );
            driver.env("AIRK_VERIFY_GATE_INDEX", fixture.indexes[2].to_string());
            if terminal_gate {
                driver.env(
                    "AIRK_VERIFY_GATE_OTHER_INDEX",
                    fixture.indexes[1].to_string(),
                );
            }
        }
        let editor_activity = std::env::var("AIRK_WORKBENCH_SWEEP")
            .is_ok_and(|modes| modes.split(',').any(|mode| mode == "activity"));
        if real_turn.is_none() && (host_controls || editor_activity) {
            use airk_core::workbench_records::{Client, Gap, GapKind, TrailEvent};
            use airk_service::workbench_records::{RecordScope, WriteResult, bind};
            let owner = bind(&installed.control)?;
            let index = fixture.indexes[2];
            let scope = RecordScope::new(index, []);
            let fixture = include_str!(
                "../../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl"
            );
            for (position, row) in fixture.lines().take(2).enumerate() {
                let mut event = TrailEvent::decode(row.as_bytes())?.draft();
                event.index_id = index;
                if editor_activity {
                    event.witness.client = Some(Client::Codex);
                    if position == 0 {
                        driver.env(
                            "AIRK_VERIFY_TRAIL_STARTED_MS",
                            event.observed_at_ms.to_string(),
                        );
                    }
                }
                if position == 0 {
                    event.gaps.push(Gap {
                        kind: GapKind::CaptureTruncated,
                        count: Some(2),
                    });
                    driver.env(
                        "AIRK_HOST_CONTROL_TRAIL_SESSION",
                        event.session_id.to_string(),
                    );
                }
                assert!(matches!(
                    owner.append(&scope, event)?,
                    WriteResult::Accepted(_)
                ));
            }
        }
        let status = driver
            .creation_flags(0x0800_0000)
            .current_dir(&root)
            .arg("scripts/ui-review/capture.mjs")
            .arg(project.to_string())
            .arg(&installed.airkctl)
            .arg(&installed.control)
            .arg(&fixture.registrations[2].root)
            .arg(fixture.owner.path())
            .env("AIRK_UI_REVIEW_ENTRY", entry)
            .status()?;
        ensure!(status.success(), "UI capture exited with {status}");
        Ok(())
    })();
    service.shutdown()?;
    capture
}

#[test]
#[ignore = "requires a private Windows console and the review Python dependencies"]
fn console_shows_progress_before_a_delayed_search_reply() -> Result<()> {
    let (install, fixture) = review_fixture(None)?;
    let service = install.start()?;
    let result = (|| -> Result<()> {
        let installed = service.installation();
        let output = fixture.owner.path().join("delayed-search");
        fs::create_dir(&output)?;
        fs::create_dir(output.join("raw"))?;
        let status = fixture_child_command("python")
            .creation_flags(0x0800_0000)
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-B", "scripts/ui-review/console.py"])
            .arg(&installed.airkctl)
            .arg(&installed.control)
            .arg(&fixture.registrations[2].root)
            .arg(&output)
            .arg(fixture.owner.path())
            .env(
                "AIRK_TEST_UI_HELD_SEARCH_SERVICE",
                service.process_id().to_string(),
            )
            .status()?;
        ensure!(
            status.success(),
            "Held Search console fixture exited with {status}"
        );
        for label in [
            "console-default-120",
            "console-explicit-120",
            "console-default-80",
            "console-explicit-80",
        ] {
            assert!(
                fs::read_to_string(output.join(format!("{label}-search-pending.txt")))?
                    .contains("Searching…")
            );
            assert!(
                fs::read_to_string(output.join(format!("{label}-search.txt")))?
                    .contains("Indexed passages")
            );
        }
        Ok(())
    })();
    service.shutdown()?;
    result
}

#[tokio::test]
async fn browser_code_search_preserves_the_review_fixture_citation() -> Result<()> {
    let (install, fixture) = review_fixture(None)?;
    let service = install.start()?;
    let outcome = async {
        let endpoint = http::HttpMcpSession::start(&fixture.control, http::Scope::none())?;
        let clock = pipe::clock(&fixture.control).await?;
        let project = fixture.projects[2];
        let index = fixture.indexes[2];
        let envelope = surface_closure::browser(
            &fixture,
            &endpoint.endpoint,
            project,
            "search.call",
            json!({
                "selection": {
                    "namespace": clock.namespace,
                    "expected_catalog_revision": clock.revision,
                    "index_ids": [index],
                    "project_ids": [project]
                },
                "method": {
                    "tools_call": {
                        "tool": "airk_find_code",
                        "arguments": {
                            "query": "wb_probe",
                            "limit": 32,
                            "max_bytes": 65536,
                            "detail": true,
                            "project_ids": [project],
                            "index_ids": [index],
                            "member_availability": "report"
                        },
                        "selection": "admin",
                        "response_mode": "full",
                        "usage_client": "unknown"
                    }
                }
            }),
        )
        .await?;
        assert_eq!(envelope["status"], "tool_result");
        let result = body(&envelope["result"])?;
        let ranking = result["ranking"]
            .as_array()
            .context("combined Code ranking")?;
        ensure!(
            ranking.iter().any(|row| {
                row["result_pointer"]
                    .as_str()
                    .and_then(|path| result.pointer(path))
                    .is_some_and(|hit| hit["path"] == "api/probe.rs" && hit["name"] == "wb_probe")
            }),
            "Code search lost the seeded wb_probe citation: {result}"
        );
        ensure!(
            ranking.iter().any(|row| {
                row["result_pointer"]
                    .as_str()
                    .and_then(|path| result.pointer(path))
                    .is_some_and(|hit| {
                        hit["path"] == "api/probe.rs"
                            && hit["line"] == 1
                            && hit["kind"] == "text"
                            && hit.get("name").is_none()
                    })
            }),
            "Code search lost the text citation without an enclosing definition: {result}"
        );
        eprintln!("Code search retained both source citations");
        Ok::<_, anyhow::Error>(())
    }
    .await;
    service.shutdown()?;
    outcome
}

#[test]
#[ignore = "runs at most two subscription prompts against one real signed-in Windows ACP client"]
fn decision_80_real_full_access_acp() -> Result<()> {
    let adapter = std::env::var("AIRK_TEST_D80_ADAPTER").context("select grok or agy")?;
    ensure!(
        matches!(adapter.as_str(), "grok" | "agy"),
        "unsupported ACP qualification adapter"
    );
    let (install, fixture) = review_fixture(std::env::var_os("AIRK_TEST_I4_CONSOLE"))?;
    let service = install.start()?;
    let outcome = (|| -> Result<()> {
        let installed = service.installation();
        let exchange = installed.root.join("full-access-acp");
        fs::create_dir(&exchange)?;
        let mut command = fixture_child_command("python");
        command
            .creation_flags(0x0800_0000)
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-B", "scripts/integrated-suite/qualify_full_access.py"])
            .arg(&installed.airkctl)
            .arg(&installed.control)
            .arg(&fixture.registrations[2].root)
            .arg(&exchange)
            .arg(fixture.projects[2].to_string())
            .arg(fixture.indexes[2].to_string())
            .arg(adapter);
        let status = command.status()?;
        ensure!(
            status.success(),
            "isolated live ACP qualification exited with {status}"
        );
        Ok(())
    })();
    service.shutdown()?;
    outcome
}

/// Give the private terminal gate a second readable member and one saved
/// record that belongs to that member, away from the turn's default index.
fn seed_terminal_gate(fixture: &Fixture) -> Result<()> {
    use airk_core::workbench_records::{RecordBody, RecordDraft};
    use airk_service::workbench_records::{RecordScope, WriteResult, bind};

    let project = fixture.projects[2];
    let index = fixture.indexes[1];
    let sql = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
    let tx = sql.unchecked_transaction()?;
    let source: String = tx.query_row(
        "SELECT id FROM index_sources WHERE index_id=?1 AND owner=1",
        [index.to_string()],
        |row| row.get(0),
    )?;
    tx.execute(
        "INSERT INTO project_index_memberships VALUES(?1,?2,1)",
        params![project.to_string(), index.to_string()],
    )?;
    tx.execute(
        "INSERT INTO project_index_scopes VALUES(?1,?2,?3,'subtree','')",
        params![project.to_string(), index.to_string(), source],
    )?;
    tx.commit()?;
    let recipe = serde_json::from_value(json!({
        "title":"Second member gate search","capture":"full_text",
        "inputs":{"query":"fixture record content"}
    }))?;
    let repo = bind(&fixture.control)?;
    ensure!(
        matches!(
            repo.save_record(
                &RecordScope::new(index, [source.parse()?]),
                RecordDraft {
                    id: Incarnation::from_bytes([0xc1; 16]).try_into()?,
                    index_id: index,
                    body: RecordBody::SavedQuery { recipe },
                }
            )?,
            WriteResult::Accepted(_)
        ),
        "the terminal gate needs one saved record on its second member"
    );
    Ok(())
}

fn review_fixture(client: Option<std::ffi::OsString>) -> Result<(I4Fixture, Fixture)> {
    review_fixture_for(client, false)
}

fn review_fixture_for(
    client: Option<std::ffi::OsString>,
    real_turn_source: bool,
) -> Result<(I4Fixture, Fixture)> {
    let client = client
        .or_else(|| std::env::var_os("AIRK_TEST_I4_AIRKCTL"))
        .context("select the matching CLI")?;
    let mut install =
        I4Fixture::prepare(&std::env::temp_dir().canonicalize()?, Path::new(&client))?;
    let fixture = Fixture::prepare_review_topology(
        RuntimeTopology {
            dedicated_is_indexed: true,
            count: 3,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: true,
        },
        Some((&install.airk, &install.control)),
        real_turn_source,
    )?;
    install.set_source_git_owner(fixture.owner.path());
    // The console picker opens the selected project's defaults on F2.
    Connection::open(install.control.join("service-1.4.sqlite3"))?.execute(
        "INSERT INTO project_default_indexes VALUES(?1,?2)",
        params![
            fixture.projects[2].to_string(),
            fixture.indexes[2].to_string()
        ],
    )?;
    Ok((install, fixture))
}

#[tokio::test]
async fn native_window_list_files_supplies_workbench_publication_binding() -> Result<()> {
    use airk_core::{service::ToolResponseMode, workbench_admission::WorkbenchPublicationBinding};

    let (install, fixture) = review_fixture(None)?;
    let service = install.start()?;
    let index = fixture.indexes[2];
    let project = fixture.projects[2];
    let window = pipe::open_window(
        &fixture.control,
        "Workbench publication read",
        vec![index],
        vec![project],
    )
    .await?;
    let response = crate::common::registry::request_for_instance(
        &fixture.control,
        ControlMethod::ToolsCall {
            tool: "airk_list_files".into(),
            arguments: serde_json::from_value(json!({
                "index_ids": [index], "project_ids": [project],
                "limit_per_index": 1, "member_availability": "report"
            }))?,
            selection: window.tool_selection(),
            response_mode: ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Workbench,
            read_attempt: None,
        },
        window.service_instance,
    )
    .await;
    pipe::close_window(&fixture.control, &window).await?;
    let response = response?;
    let ControlResponse::ToolResult { result } = response else {
        anyhow::bail!(
            "native publication read was refused: {}",
            serde_json::to_string(&response)?
        );
    };
    let binding = WorkbenchPublicationBinding::from_snapshot_read(&result)
        .map_err(|code| anyhow::anyhow!("native publication read failed: {code}: {result}"))?;
    assert_eq!(binding.scope.selection, window.source());
    assert_eq!(binding.scope.index_ids, [index]);
    assert_eq!(binding.scope.project_ids, [project]);
    let [member] = binding.publication_vector.members.as_slice() else {
        anyhow::bail!("expected the selected index publication");
    };
    assert_eq!(member.index_id, index);
    assert!(
        member.current().is_some(),
        "selected index has no current publication"
    );
    service.shutdown()
}

#[tokio::test]
async fn editor_and_cli_share_clipped_citation_ranges() -> Result<()> {
    const QUERY: &str = "citationbudgetmarker";
    let client =
        std::env::var_os("AIRK_TEST_I4_CONSOLE").context("select the debug console client")?;
    let (install, fixture) = review_fixture(Some(client))?;
    let registration = &fixture.registrations[2];
    let source = Path::new(&registration.root);
    let mut passages = std::collections::BTreeMap::new();
    for ordinal in 1..=16 {
        let name = format!("citation-parity-{ordinal:02}.txt");
        let text = format!(
            "{QUERY} reference {ordinal:02}\n{}",
            "This clause describes a retained source line and a dated observation.\n".repeat(9)
        );
        fs::write(source.join(&name), &text)?;
        passages.insert(name, text);
    }
    let kernel = airk_kernel::Kernel::open_service_collection(
        source,
        Some(PathBuf::from(&registration.data_root)),
        &registration.collection,
    )?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    drop(kernel);

    let service = install.start()?;
    let outcome = async {
        let project = fixture.projects[2];
        let index = fixture.indexes[2];
        let window = pipe::open_window(
            &fixture.control,
            "Clipped citations",
            vec![index],
            vec![project],
        )
        .await?;
        let args = json!({
            "query":QUERY,"mode":"lexical","limit":16,"max_bytes":8192,"response_mode":"full",
            "index_ids":[index],"project_ids":[project],"member_availability":"report"
        })
        .to_string();
        let argv = [
            "--output=json",
            "tools",
            "call",
            "airk_search",
            "--args",
            &args,
        ];
        let cli = Ctl::new()
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .window(window.clone())
            .args(argv)
            .output()?;
        ensure!(
            cli.status.success(),
            "CLI Search failed: {}",
            String::from_utf8_lossy(&cli.stderr)
        );
        let cli = body(&serde_json::from_slice(&cli.stdout)?)?;

        let mut editor = AgentParitySession::start(&fixture)?;
        let selected = editor.call(json!({"scope_select":{"selection":window.selection}}))?;
        assert_eq!(selected["status"], "scope", "{selected}");
        let invoked = editor.call(json!({"invoke":{"argv":argv,"deadline_ms":15000}}))?;
        assert_eq!(invoked["exit_code"], 0, "{invoked}");
        let editor = body(&serde_json::from_str(
            invoked["stdout"].as_str().context("editor Search output")?,
        )?)?;
        pipe::close_window(&fixture.control, &window).await?;

        let mut comparable = Vec::new();
        for (label, page) in [("CLI", &cli), ("editor", &editor)] {
            ensure!(page["schema"] == "airk.combined-read/1", "{label}: {page}");
            let member = member_body(page, &page["members"][0])?;
            let hits = member["hits"].as_array().context("Search hits missing")?;
            let mut clipped = false;
            for hit in hits {
                let file = hit["citation"]["path"]
                    .as_str()
                    .context("citation path missing")?;
                let expected = passages.get(file).context("unexpected Search path")?;
                let text = hit["text"].as_str().context("passage text missing")?;
                ensure!(
                    expected.starts_with(text),
                    "{label} altered the indexed passage"
                );
                assert_eq!(hit["citation"]["start_line"], 1);
                let end = 1 + text.as_bytes()[..text.len().saturating_sub(1)]
                    .iter()
                    .filter(|&&byte| byte == b'\n')
                    .count();
                assert_eq!(hit["citation"]["end_line"], end);
                if hit["truncated"] == true && text.len() < expected.trim_end().len() {
                    assert!(
                        end < expected.lines().count(),
                        "{label} did not clip a citation"
                    );
                    clipped = true;
                }
            }
            ensure!(clipped, "{label} returned no budget-clipped citation");
            let mut normalized = management_scope_comparison(page, "window", false)?;
            // The native receipt validator checks these derivatives of the member grant.
            for field in ["selection_digest", "scope_digest"] {
                let digest = &mut normalized["members"][0]["result"]["source_verification"][field];
                if !digest.is_null() {
                    let _: Sha256Digest = serde_json::from_value(digest.take())?;
                }
            }
            comparable.push(normalized);
        }
        if let Some(difference) = first_difference(&comparable[0], &comparable[1], "") {
            anyhow::bail!("CLI and editor Search differ: {difference}");
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    let cleanup = service.shutdown();
    outcome.and(cleanup)
}

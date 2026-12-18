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
            helper: false,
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
async fn console_and_cli_share_clipped_citation_ranges() -> Result<()> {
    use airk_core::workbench_scoring::SEARCH_KEY;

    const QUERY: &str = "citationbudgetmarker";
    let client =
        std::env::var_os("AIRK_TEST_I4_CONSOLE").context("select the debug console client")?;
    let python = std::env::var_os("AIRK_TEST_UI_PYTHON").context("select Python with pywin32")?;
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
        set_agent_tool(&fixture.control, SEARCH_KEY, false).await?;
        let installed = service.installation();
        let project = fixture.projects[2].to_string();
        let index = fixture.indexes[2].to_string();
        let cli_output = fixture_child_command(&installed.airkctl)
            .arg("--service-runtime-dir")
            .arg(&installed.control)
            .args([
                "search",
                QUERY,
                "--project",
                &project,
                "--index",
                &index,
                "--output=json",
            ])
            .output()?;
        ensure!(
            cli_output.status.success(),
            "CLI Search failed: {}",
            String::from_utf8_lossy(&cli_output.stderr)
        );
        let cli = body(&serde_json::from_slice(&cli_output.stdout)?)?;
        let lane = installed.root.join("search-parity.jsonl");
        let driver = fixture_child_command(python)
            .creation_flags(0x0800_0000)
            .args(["-B", "scripts/ui-review/search_parity.py"])
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .arg(&installed.airkctl)
            .arg(&installed.control)
            .arg(source)
            .arg(QUERY)
            .arg(&lane)
            .output()?;
        ensure!(
            driver.status.success(),
            "Console Search driver failed: {}",
            String::from_utf8_lossy(&driver.stderr)
        );
        let console = fs::read_to_string(lane)?
            .lines()
            .map(serde_json::from_str::<Value>)
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .find(|row| row["structuredContent"]["schema"] == "airk.combined-read/1")
            .context("console Search response missing")?;
        let console = body(&console)?;

        let mut comparable = Vec::new();
        for (label, page) in [("CLI", &cli), ("console", &console)] {
            assert_eq!(page["schema"], "airk.combined-read/1");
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
            anyhow::bail!("CLI and console Search differ: {difference}");
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    let cleanup = service.shutdown();
    outcome.and(cleanup)
}

#[tokio::test]
async fn console_keeps_passages_until_the_project_read_scope_changes() -> Result<()> {
    exercise_console_revision(false).await
}

#[tokio::test]
#[ignore = "diagnoses Send with a delayed publication read in a private Windows I4 install"]
async fn console_send_after_delayed_post_claim_observation() -> Result<()> {
    exercise_console_revision(true).await
}

async fn exercise_console_revision(delay_post_claim_read: bool) -> Result<()> {
    use crate::common::registry::request;
    use airk_core::{
        catalog_management::{CatalogEntity, CatalogItem, CatalogOperation, CatalogRequest},
        index_catalog::CatalogRevision,
        service::{JobKind, RequestKey},
    };
    let (install, fixture) = review_fixture(std::env::var_os("AIRK_TEST_I4_CONSOLE"))?;
    let service = install.start()?;
    let installed = service.installation();
    let source = Path::new(&fixture.registrations[2].root);
    // Shutdown removes a successful I4 installation. A failed run keeps its complete transcript.
    let exchange = installed.root.join("passage-observations");
    fs::create_dir(&exchange)?;
    let mut command = fixture_child_command("python");
    command
        .creation_flags(0x0800_0000)
        .args(["-B", "scripts/ui-review/passage_revision.py"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .arg(&installed.airkctl)
        .arg(&installed.control)
        .arg(source)
        .arg(&exchange);
    command.env(
        "AIRK_TEST_I4_RECONNECT_SERVICE",
        service.process_id().to_string(),
    );
    command.env_remove("AIRK_TEST_UI_DELAY_POST_CLAIM_READ");
    if delay_post_claim_read {
        command.env(
            "AIRK_TEST_UI_DELAY_POST_CLAIM_READ",
            service.process_id().to_string(),
        );
    }
    let mut terminal = OwnedProcess::start_with_process_limit(command, 8)?;
    async fn ready(terminal: &mut OwnedProcess, exchange: &Path, stage: &str) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(45);
        while !exchange.join(format!("{stage}.ready")).exists() {
            ensure!(
                terminal.child.try_wait()?.is_none() && Instant::now() < deadline,
                "console failed before {stage} at driver step {}: {}",
                fs::read_to_string(exchange.join("driver-step.txt")).unwrap_or_default(),
                fs::read_to_string(exchange.join("failure.txt")).unwrap_or_default()
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        Ok(())
    }
    ready(&mut terminal, &exchange, "reconnected").await?;
    let held_frame = fs::read_to_string(exchange.join("reconnected-with-service-held.txt"))?;
    ensure!(
        held_frame.contains("Press F5 to review the draft.") && held_frame.contains("> exc"),
        "the restored draft and retained filter did not paint while the disposable service was held"
    );
    let ControlResponse::Logs { page } =
        request(&fixture.control, ControlMethod::Logs { limit: 32 }).await?
    else {
        anyhow::bail!("disposable service connection diagnostics unavailable")
    };
    let owner_drops: Vec<_> = page
        .records
        .iter()
        .filter(|row| {
            row.kind == airk_core::service_logs::LogKind::ConnectionFailed
                && row.code.as_deref() == Some("owner_channel_disconnected")
        })
        .collect();
    ensure!(
        matches!(owner_drops.as_slice(), [row] if row.count == 1 && row.job.is_none() && row.project.is_none()),
        "expected one content-free owner disconnect diagnostic"
    );
    fs::write(
        exchange.join("reconnected.done"),
        b"owner disconnect checked",
    )?;
    ready(&mut terminal, &exchange, "publication").await?;
    let project = fixture.registrations[2].binding;
    let response = request(
        &fixture.control,
        ControlMethod::Pause {
            project,
            paused: false,
        },
    )
    .await?;
    ensure!(
        matches!(response, ControlResponse::Registered { project } if !project.paused),
        "index did not resume"
    );
    let excerpt = source.join("api/relationship.ts");
    let mut changed = fs::read(&excerpt)?;
    changed.extend_from_slice(b"\n// The private fixture published another indexed revision.\n");
    fs::write(excerpt, changed)?;
    super::management_evidence::publish_job(&fixture, 2, JobKind::Index, [83; 16]).await?;
    fs::write(exchange.join("publication.done"), b"published")?;

    async fn apply_catalog_change(
        control: &Path,
        revision: CatalogRevision,
        nonce: u8,
        operation: CatalogOperation,
    ) -> Result<()> {
        let ControlResponse::RequestEpoch { namespace, epoch } =
            request(control, ControlMethod::RequestEpoch).await?
        else {
            anyhow::bail!("fixture request epoch unavailable")
        };
        let mutation = CatalogRequest {
            caller: Incarnation::from_bytes([84; 16]),
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            expected_catalog_revision: revision,
            operation,
        };
        let ControlResponse::CatalogPreview { preview_digest, .. } = request(
            control,
            ControlMethod::CatalogPreview {
                request: mutation.clone(),
            },
        )
        .await?
        else {
            anyhow::bail!("fixture catalog change did not preview")
        };
        let response = request(
            control,
            ControlMethod::CatalogApply {
                request: mutation,
                preview_digest,
            },
        )
        .await?;
        ensure!(
            matches!(response, ControlResponse::CatalogApplied { .. }),
            "fixture catalog change did not apply: {}",
            serde_json::to_string(&response)?
        );
        Ok(())
    }

    ready(&mut terminal, &exchange, "other-project").await?;
    apply_catalog_change(
        &fixture.control,
        pipe::clock(&fixture.control).await?.revision,
        85,
        CatalogOperation::CreateProject {
            id: QueryProjectId::from_identity(Incarnation::from_bytes([86; 16])),
            name: "Unrelated fixture project".into(),
        },
    )
    .await?;
    fs::write(
        exchange.join("other-project.done"),
        b"unrelated project created",
    )?;

    ready(&mut terminal, &exchange, "narrowed-project").await?;
    let revision = pipe::clock(&fixture.control).await?.revision;
    let project_id = fixture.projects[2];
    let index_id = fixture.indexes[2];
    let read_catalog = |entity| {
        request(
            &fixture.control,
            ControlMethod::CatalogDetail {
                entity,
                expected_catalog_revision: Some(revision),
            },
        )
    };
    let ControlResponse::CatalogDetail { detail, .. } =
        read_catalog(CatalogEntity::Project { id: project_id }).await?
    else {
        anyhow::bail!("fixture Project did not resolve")
    };
    let Some(CatalogItem::Project(project)) = detail.item else {
        anyhow::bail!("fixture Project is absent")
    };
    let ControlResponse::CatalogDetail { detail, .. } = read_catalog(CatalogEntity::Membership {
        project_id,
        index_id,
    })
    .await?
    else {
        anyhow::bail!("fixture membership did not resolve")
    };
    let Some(CatalogItem::Membership(mut membership)) = detail.item else {
        anyhow::bail!("fixture membership is absent")
    };
    let [root] = membership.scope.as_mut_slice() else {
        anyhow::bail!("expected one source root in the original membership")
    };
    ensure!(
        root.path.is_empty(),
        "expected read access to the whole source root"
    );
    // Keep the index readable, but withdraw access to api/relationship.ts.
    root.path = "impl".into();
    let previous_membership_revision = membership.revision;
    membership.revision = previous_membership_revision.next()?;
    apply_catalog_change(
        &fixture.control,
        revision,
        87,
        CatalogOperation::SetMembership {
            expected_membership_revision: Some(previous_membership_revision),
            expected_scope_revision: project.scope_revision,
            membership,
        },
    )
    .await?;
    fs::write(
        exchange.join("narrowed-project.done"),
        b"membership narrowed to impl",
    )?;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(status) = terminal.child.try_wait()? {
            ensure!(
                status.success(),
                "terminal failed: {}",
                fs::read_to_string(exchange.join("failure.txt")).unwrap_or_default()
            );
            break;
        }
        ensure!(Instant::now() < deadline, "terminal verification timed out");
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    let scope_change = fs::read_to_string(exchange.join("scope-change.txt"))?;
    ensure!(
        scope_change.contains("Draft kept. Run /search again."),
        "missing scope-change notice: {scope_change}"
    );
    for entry in fs::read_dir(&exchange)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("admission-")
        {
            for line in fs::read_to_string(entry.path())?.lines() {
                eprintln!("I4 admission {line}");
            }
        }
    }
    service.shutdown()?;
    Ok(())
}

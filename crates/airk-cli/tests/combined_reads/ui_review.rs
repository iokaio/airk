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
    let (install, fixture) = review_fixture(None)?;
    let service = install.start()?;
    let capture = (|| -> Result<()> {
        let installed = service.installation();
        let project = fixture.projects[2];
        let entry = airkctl::admin::browser_entry_for_fixture(
            &installed.control,
            env!("CARGO_PKG_VERSION"),
            "/admin/spaces/service/manage/index-library",
        )
        .map_err(|error| anyhow::anyhow!("Browser launch refused: {}", error.code))?;
        let status = fixture_child_command(node)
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

fn review_fixture(client: Option<std::ffi::OsString>) -> Result<(I4Fixture, Fixture)> {
    let client = client
        .or_else(|| std::env::var_os("AIRK_TEST_I4_AIRKCTL"))
        .context("select the matching CLI")?;
    let mut install =
        I4Fixture::prepare(&std::env::temp_dir().canonicalize()?, Path::new(&client))?;
    let fixture = Fixture::prepare_topology(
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
    let response = airk_cli::service_runtime::request_for_instance(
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
async fn console_refuses_stale_passages_after_live_publication_and_catalog_changes() -> Result<()> {
    exercise_console_revision(false).await
}

#[tokio::test]
#[ignore = "diagnoses Send with a delayed publication read in a private Windows I4 install"]
async fn console_send_after_delayed_post_claim_observation() -> Result<()> {
    exercise_console_revision(true).await
}

async fn exercise_console_revision(delay_post_claim_read: bool) -> Result<()> {
    use airk_cli::service_runtime::request;
    use airk_core::{
        catalog_management::{CatalogOperation, CatalogRequest},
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

    ready(&mut terminal, &exchange, "scope").await?;
    let ControlResponse::RequestEpoch { namespace, epoch } =
        request(&fixture.control, ControlMethod::RequestEpoch).await?
    else {
        anyhow::bail!("fixture request epoch unavailable")
    };
    let mutation = CatalogRequest {
        caller: Incarnation::from_bytes([84; 16]),
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([85; 16]),
        },
        expected_catalog_revision: pipe::clock(&fixture.control).await?.revision,
        operation: CatalogOperation::CreateProject {
            id: airk_core::index_catalog::QueryProjectId::from_identity(Incarnation::from_bytes(
                [86; 16],
            )),
            name: "New fixture scope".into(),
        },
    };
    let ControlResponse::CatalogPreview { preview_digest, .. } = request(
        &fixture.control,
        ControlMethod::CatalogPreview {
            request: mutation.clone(),
        },
    )
    .await?
    else {
        anyhow::bail!("catalog scope change did not preview")
    };
    let response = request(
        &fixture.control,
        ControlMethod::CatalogApply {
            request: mutation,
            preview_digest,
        },
    )
    .await?;
    ensure!(
        matches!(response, ControlResponse::CatalogApplied { .. }),
        "catalog scope change did not apply"
    );
    fs::write(exchange.join("scope.done"), b"catalog advanced")?;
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
    let scope_refusal = fs::read_to_string(exchange.join("scope-refusal.txt"))?;
    ensure!(
        scope_refusal == "scoped_read_unavailable",
        "unexpected stale window refusal: {scope_refusal}"
    );
    eprintln!("Console refused the superseded window using {scope_refusal}");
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

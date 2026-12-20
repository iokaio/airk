// SPDX-License-Identifier: Apache-2.0
//! Windows T02 transition proof through a disposable I4 pair.

use super::super::{
    body, common, fixture_child_command, http, member_body, read_retry, settle_genesis,
    source_fixture_owner,
};
use super::fixture_changes::FixtureChanges;
use airk_core::{
    DocumentLocation, Hit,
    catalog_management::{CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
    catalog_setup::{IndexSetupDraft, IndexSetupReceipt, SetupStage},
    index_catalog::{IndexId, QueryProjectId},
    service::{
        ControlMethod, ControlResponse, JobKind, JobOutcome, JobRecord, JobState, ToolResponseMode,
        ToolSelection,
    },
    service_resources::{ResourceSnapshot, WaitReason},
    usage::ClientFamily,
};
use airk_store::service::registry::ServiceRegistry;
use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use common::i4_fixture::{I4Fixture, I4Service};
use http_body_util::{BodyExt, Full, Limited};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    mem::ManuallyDrop,
    path::Path,
    process::Output,
    time::{Duration, Instant},
};

const WRITER: &str = "exporter/src/csv.rs";
const WORKBOOK: &str = "payments/Payments.xlsx";
const WRITER_BYTES: &[u8] =
    include_bytes!("../../../../fixtures/workbench-v2/workspace/exporter/src/csv.rs");
const WORKBOOK_BYTES: &[u8] =
    include_bytes!("../../../../fixtures/workbench-v2/workspace/payments/Payments.xlsx");
const NAME: &str = "Trim Payments";
const MCP_UNKNOWN: (&str, &str) = (
    "UNKNOWN_TOOL",
    "Use the tools/list catalog. Other AIRK operations are available through airk.",
);
const SCOPED_UNAVAILABLE: (&str, &str) = (
    "scoped_read_unavailable",
    "Open read refused: scoped_read_unavailable.",
);

fn prepare_empty_catalog(control: &Path, service_image: &Path) -> Result<()> {
    let namespace = airk_kernel::service_broker::new_instance_id()?;
    drop(ServiceRegistry::open(control, namespace)?);
    // I4 uses foreground service admission, which does not settle Genesis.
    settle_genesis(
        control,
        airk_cli::runtime_pair::engine_identity_at(service_image)?,
    )?;
    let mut registry = ServiceRegistry::open_saved(control)?;
    for kind in [CatalogKind::Indexes, CatalogKind::Projects] {
        let page = registry
            .catalog_page(&CatalogPageRequest {
                kind,
                index_id: None,
                project_id: None,
                after: None,
                expected_catalog_revision: None,
                limit: 1,
                max_bytes: MAX_PAGE_BYTES,
            })
            .context("fresh I4 catalog must admit the page read that precedes folder preview")?;
        ensure!(
            page.namespace == namespace && page.items.is_empty() && page.continuation.is_none(),
            "fresh I4 catalog contains unexpected entries: {page:?}"
        );
    }
    Ok(())
}

#[test]
fn trim_t02_windows_empty_catalog_preflight() -> Result<()> {
    let owner = source_fixture_owner()?;
    let control = owner.path().join("control");
    airk_cli::local_ipc::prepare_root(&control)?;
    prepare_empty_catalog(&control, Path::new(env!("CARGO_BIN_EXE_airksvc")))
}

#[test]
fn trim_t02_windows_isolated_cli_and_agent_refusals() -> Result<()> {
    let client =
        common::i4_fixture::isolated_client(std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))?;
    let owner = source_fixture_owner()?;
    let source = owner.path().join("source");
    for (relative, bytes) in [(WRITER, WRITER_BYTES), (WORKBOOK, WORKBOOK_BYTES)] {
        let path = source.join(relative);
        fs::create_dir_all(path.parent().context("fixture source parent")?)?;
        fs::write(path, bytes)?;
    }
    let mut fixture = I4Fixture::prepare(owner.path(), &client)?;
    prepare_empty_catalog(&fixture.control, &fixture.airk)?;
    fixture.set_source_git_owner(owner.path());
    let owned_root = owner
        .path()
        .parent()
        .context("private fixture container")?
        .to_owned();
    // The service can still hold the source, Git configuration and I4 storage
    // after failed startup or drain. Suppress outer cleanup until native
    // shutdown verifies process exit and releases the service lease.
    let owner = ManuallyDrop::new(owner);
    eprintln!("Windows journey fixture root: {}", owned_root.display());
    let service = fixture.start().with_context(|| {
        format!(
            "fixture retained at {} after startup failure",
            owned_root.display()
        )
    })?;
    let result = journey(&service, owner.path(), &source);
    let cleanup = service
        .shutdown()
        .with_context(|| {
            format!(
                "fixture retained at {} after shutdown failure",
                owned_root.display()
            )
        })
        .and_then(|()| {
            drop(ManuallyDrop::into_inner(owner));
            ensure!(
                !owned_root.try_exists()?,
                "private fixture remained at {}",
                owned_root.display()
            );
            Ok(())
        });
    match (result, cleanup) {
        (Ok(mut receipt), Ok(())) => {
            receipt["fixture_clean"] = json!(true);
            eprintln!("Trim cancellation and recovery: {receipt}");
            Ok(())
        }
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(test), Err(cleanup)) => {
            Err(test.context(format!("fixture shutdown also failed: {cleanup:#}")))
        }
    }
}

/// Explicit targets only. Scoped reads carry the catalog project to take the
/// nonstarting, native window route rather than relying on CLI autostart.
fn cli(fixture: &I4Fixture, control: &Path, args: &[&str]) -> Result<Output> {
    let mut command = fixture_child_command(&fixture.airkctl);
    let scratch = fixture.root.join("tmp");
    command
        .current_dir(&fixture.root)
        .env("TEMP", &scratch)
        .env("TMP", &scratch)
        .env_remove("AIRK_MCP_RESPONSE_MODE")
        .arg("--service-runtime-dir")
        .arg(control)
        .args(["--output", "json"])
        .args(args);
    let until = Instant::now() + Duration::from_secs(35);
    read_retry::once_until(&command, until).with_context(|| format!("CLI {args:?}"))
}

fn ok(fixture: &I4Fixture, args: &[&str]) -> Result<Value> {
    let output = cli(fixture, &fixture.control, args)?;
    ensure!(
        output.status.success(),
        "CLI {args:?} failed ({}): stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    serde_json::from_slice(&output.stdout).with_context(|| format!("decode CLI {args:?}"))
}

fn journey(service: &I4Service, owner: &Path, source: &Path) -> Result<Value> {
    let fixture = service.installation();
    let storage = fixture.root.join("data").join("payments-index");
    let source_text = source.to_str().context("fixture source path")?;
    let storage_text = storage.to_str().context("fixture storage path")?;
    let absent = owner.join("absent-control");
    let missing = cli(
        fixture,
        &absent,
        &[
            "folder",
            "add",
            source_text,
            "--name",
            NAME,
            "--storage",
            storage_text,
        ],
    )?;
    let failure: Value = serde_json::from_slice(&missing.stderr)?;
    ensure!(
        missing.status.code() == Some(3)
            && missing.stdout.is_empty()
            && failure["code"] == "service_unavailable",
        "explicit target did not report service absence: {missing:?}"
    );
    let missing_storage = cli(
        fixture,
        &fixture.control,
        &["folder", "add", source_text, "--name", NAME],
    )?;
    ensure!(
        missing_storage.status.code() == Some(2) && missing_storage.stdout.is_empty(),
        "{missing_storage:?}"
    );
    ensure!(
        !absent.try_exists()? && !storage.try_exists()?,
        "refusals left filesystem effects"
    );

    let doctor = ok(fixture, &["doctor"])?;
    ensure!(doctor["installation"]["state"] == "unverified", "{doctor}");
    ensure!(
        doctor["service"]["state"] == "running"
            && doctor["service"]["health"]["process_id"] == json!(service.process_id()),
        "doctor observed a different service: {doctor}"
    );

    let preview = ok(
        fixture,
        &[
            "folder",
            "add",
            source_text,
            "--name",
            NAME,
            "--storage",
            storage_text,
        ],
    )?;
    let draft: IndexSetupDraft = serde_json::from_value(preview["draft"].clone())?;
    draft.validate()?;
    ensure!(
        draft.request.name == NAME
            && !draft.request.setup_watch
            && draft.request.sources.len() == 1,
        "the preview changed source or watch policy"
    );
    ensure!(Path::new(&draft.request.registration.root).canonicalize()? == source.canonicalize()?);
    // Windows may use a verbatim spelling in the draft. Both paths name the
    // same missing leaf under the already opened private data directory.
    let reviewed_storage = Path::new(&draft.request.registration.data_root);
    ensure!(
        reviewed_storage.file_name() == storage.file_name()
            && reviewed_storage
                .parent()
                .context("reviewed storage parent")?
                .canonicalize()?
                == storage
                    .parent()
                    .context("fixture storage parent")?
                    .canonicalize()?,
        "preview selected different storage"
    );
    let draft_path = fixture.root.join("tmp").join("payments-review.json");
    fs::write(&draft_path, serde_json::to_vec(&preview)?)?;
    let draft_path = draft_path.to_str().context("fixture review path")?;
    let observe = || ok(fixture, &["folder", "receipt", "--draft-file", draft_path]);
    let before = observe()?;
    ensure!(
        before.get("receipt") == Some(&Value::Null) && !storage.try_exists()?,
        "preview reserved or created storage: {before}"
    );
    // Leave this review unapplied and create a new one. A reviewed draft is
    // not approval and must not acquire storage or an outcome when another
    // review for the same original source is later approved.
    let approved = ok(
        fixture,
        &[
            "folder",
            "add",
            source_text,
            "--name",
            NAME,
            "--storage",
            storage_text,
        ],
    )?;
    let approved_draft: IndexSetupDraft = serde_json::from_value(approved["draft"].clone())?;
    approved_draft.validate()?;
    ensure!(
        approved_draft.request.key != draft.request.key
            && approved_draft.request.registration.root == draft.request.registration.root
            && approved_draft.request.registration.data_root
                == draft.request.registration.data_root
            && !storage.try_exists()?,
        "a fresh review must leave both the abandoned review and storage untouched"
    );
    let approved_path = fixture.root.join("tmp").join("payments-approval.json");
    fs::write(&approved_path, serde_json::to_vec(&approved)?)?;
    let approved_path = approved_path.to_str().context("fixture approval path")?;
    let applied = ok(
        fixture,
        &["folder", "approve", "--draft-file", approved_path],
    )?;
    let receipt: IndexSetupReceipt = serde_json::from_value(applied["receipt"].clone())?;
    receipt.validate()?;
    let observed = ok(
        fixture,
        &["folder", "receipt", "--draft-file", approved_path],
    )?;
    ensure!(
        receipt.stage == SetupStage::Ready
            && receipt.request == approved_draft.request
            && observed["receipt"] == applied["receipt"]
            && observe()?.get("receipt") == Some(&Value::Null)
            && storage.is_dir(),
        "approval and exact-key observation diverged: {observed}"
    );

    let index = receipt.index_id;
    let index_text = index.to_string();
    let project = QueryProjectId::from_identity(receipt.operation_id).to_string();
    let original_job = refresh(service, &index_text, &receipt)?;
    let digest = format!("{:x}", Sha256::digest(WRITER_BYTES));
    let first = writer_evidence(fixture, &project, index, "submitted_at", &digest)?;
    let sheet = scoped_search(fixture, &project, index, "bank posts payout", "payments/")?;
    let sheet_hits = hits(&sheet)?;
    let workbook_hash = format!("{:x}", Sha256::digest(WORKBOOK_BYTES));
    ensure!(
        matches!(sheet_hits.as_slice(), [hit] if hit.citation.path == WORKBOOK
            && hit.citation.content_hash == workbook_hash
            && matches!(&hit.citation.location, DocumentLocation::WorksheetRow { sheet, row: 18 } if sheet == "Payouts")
            && hit.text.contains("the date the bank posts the payout")),
        "search did not retain the tracked workbook row: {sheet}"
    );
    ensure!(
        first["publication"]["token"].is_string()
            && first["publication"]["token"] == sheet["publication"]["token"],
        "writer and workbook are not from the same publication"
    );
    status(fixture, &project, index, &first)?;
    agent_refusals(service, index)?;
    owner_positive_control(service, index, &digest)?;

    let updated = std::str::from_utf8(WRITER_BYTES)?.replace("submitted_at", "posted_at");
    ensure!(
        updated.as_bytes() != WRITER_BYTES,
        "fixture no longer contains the old identifier"
    );
    fs::write(source.join(WRITER), updated.as_bytes())?;
    let mut canceled = cancel_rebuild(service, &index_text, &receipt)?;
    let after_cancel = scoped_search(fixture, &project, index, "posted_at", "exporter/")?;
    ensure!(
        after_cancel["publication"] == first["publication"] && hits(&after_cancel)?.is_empty(),
        "canceled refresh exposed the new content or changed the publication: {after_cancel}"
    );
    canceled["publication_after_cancel"] = after_cancel["publication"].clone();
    let edited_job = refresh(service, &index_text, &receipt)?;
    ensure!(
        canceled["job"]["id"] != json!(edited_job.id),
        "recovery must use a fresh job after cancellation"
    );
    ensure!(
        original_job.id != edited_job.id,
        "refresh reused a terminal job"
    );
    let changed_hash = format!("{:x}", Sha256::digest(updated.as_bytes()));
    let changed = writer_evidence(fixture, &project, index, "posted_at", &changed_hash)?;
    ensure!(
        changed["publication"]["token"] != first["publication"]["token"],
        "saved edit did not produce a new publication: {changed}"
    );
    let retired = scoped_search(fixture, &project, index, "submitted_at", "exporter/")?;
    ensure!(
        retired["publication"] == changed["publication"]
            && retired["truncated"] == false
            && hits(&retired)?.is_empty(),
        "the old identifier remained in the publication: {retired}"
    );
    status(fixture, &project, index, &changed)?;
    ensure!(
        fs::read(source.join(WRITER))? == updated.as_bytes()
            && fs::read(source.join(WORKBOOK))? == WORKBOOK_BYTES,
        "reads or indexing modified the fixture sources"
    );
    canceled["recovered_job"] = serde_json::to_value(edited_job)?;
    canceled["recovered_publication"] = changed["publication"].clone();
    canceled["original_source"] = json!(source.join(WRITER));
    Ok(canceled)
}

fn cancel_rebuild(service: &I4Service, index: &str, receipt: &IndexSetupReceipt) -> Result<Value> {
    let fixture = service.installation();
    let mut changes = FixtureChanges::watch(&fixture.control)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let idle = runtime.block_on(async {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            let snapshot = resources(service, until).await?;
            if snapshot.running_jobs == 0 {
                break Ok::<_, anyhow::Error>(snapshot);
            }
            changes.startup_step(until).await?;
        }
    })?;
    // Hold the real quota ledger after the first publication created it.
    // Worker admission checks cancellation at this lock while the service
    // still owns the indexing reservation.
    let ledger = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(Path::new(&receipt.request.registration.data_root).join(".quota-1.4/ledger.lock"))?;
    ledger.try_lock()?;
    let until = Instant::now() + Duration::from_secs(20);
    let reply = ok(fixture, &["index", "refresh", "--index", index])?;
    let submitted: JobRecord = serde_json::from_value(reply["job"].clone())?;
    ensure!(
        submitted.kind == JobKind::Index
            && submitted.project == receipt.request.registration.binding,
        "refresh admitted a different job: {submitted:?}"
    );
    let (waiting, active, settled, canceled) = runtime.block_on(async {
        let (waiting, active) = loop {
            let observed = job_once(service, &submitted, until).await?;
            ensure!(
                matches!(observed.state, JobState::Pending | JobState::Running),
                "job settled with its quota ledger held: {observed:?}"
            );
            if observed.state == JobState::Running {
                let worker = tokio::time::timeout_at(
                    until.into(),
                    service.request_once(ControlMethod::Worker {
                        project: submitted.project,
                    }),
                )
                .await??;
                if let ControlResponse::Worker {
                    waiting: Some(waiting),
                    ..
                } = worker
                    && waiting.job == submitted.id
                    && waiting.reason == WaitReason::NativeLock
                {
                    let snapshot = resources(service, until).await?;
                    if snapshot.running_jobs == 1
                        && snapshot.extraction_threads_reserved > idle.extraction_threads_reserved
                        && snapshot.background_io_reserved_bytes_per_second
                            > idle.background_io_reserved_bytes_per_second
                    {
                        break (waiting, snapshot);
                    }
                }
            }
            changes.startup_step(until).await?;
        };

        let response = tokio::time::timeout_at(
            until.into(),
            service.request_once(ControlMethod::Cancel { id: submitted.id }),
        )
        .await??;
        ensure!(
            matches!(response, ControlResponse::Job { job } if job.id == submitted.id),
            "native cancellation did not acknowledge the submitted job"
        );
        loop {
            let observed = job_once(service, &submitted, until).await?;
            ensure!(
                matches!(observed.state, JobState::Running | JobState::Canceled),
                "canceled refresh ended unexpectedly: {observed:?}"
            );
            let snapshot = resources(service, until).await?;
            if observed.state == JobState::Canceled
                && snapshot.running_jobs == idle.running_jobs
                && snapshot.extraction_threads_reserved == idle.extraction_threads_reserved
                && snapshot.background_io_reserved_bytes_per_second
                    == idle.background_io_reserved_bytes_per_second
            {
                ensure!(
                    observed.outcome == Some(JobOutcome::Canceled),
                    "cancellation did not retain a typed outcome: {observed:?}"
                );
                return Ok::<_, anyhow::Error>((waiting, active, snapshot, observed));
            }
            changes.startup_step(until).await?;
        }
    })?;
    drop(ledger);
    Ok(
        json!({"job": canceled, "idle": idle, "waiting_before_cancel": waiting, "before_cancel": active, "after_cancel": settled}),
    )
}

async fn job_once(service: &I4Service, submitted: &JobRecord, until: Instant) -> Result<JobRecord> {
    let reply = tokio::time::timeout_at(
        until.into(),
        service.request_once(ControlMethod::Job { id: submitted.id }),
    )
    .await??;
    let ControlResponse::Job { job } = reply else {
        anyhow::bail!(
            "native job observation refused: {}",
            serde_json::to_string(&reply)?
        );
    };
    ensure!(
        job.id == submitted.id && job.project == submitted.project,
        "observed an unexpected job: {job:?}"
    );
    Ok(job)
}

async fn resources(service: &I4Service, until: Instant) -> Result<Box<ResourceSnapshot>> {
    let response =
        tokio::time::timeout_at(until.into(), service.request_once(ControlMethod::Resources))
            .await??;
    let ControlResponse::Resources {
        observation,
        configuration_error: false,
        ..
    } = response
    else {
        anyhow::bail!(
            "native resources unavailable: {}",
            serde_json::to_string(&response)?
        );
    };
    Ok(observation)
}

fn refresh(service: &I4Service, index: &str, receipt: &IndexSetupReceipt) -> Result<JobRecord> {
    let fixture = service.installation();
    // Watch before submitting, then use notifications only as wakeups for the
    // native job observation. A notification never counts as publication.
    let mut changes = FixtureChanges::watch(&fixture.control)?;
    let reply = ok(fixture, &["index", "refresh", "--index", index])?;
    let submitted: JobRecord = serde_json::from_value(reply["job"].clone())?;
    ensure!(
        submitted.project == receipt.request.registration.binding
            && submitted.kind == JobKind::Index,
        "refresh returned a job for another scope: {reply}"
    );
    let until = Instant::now() + airk_host::test_support::scaled_wait(Duration::from_secs(90));
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            loop {
                let reply = tokio::time::timeout_at(
                    until.into(),
                    service.request_once(ControlMethod::Job { id: submitted.id }),
                )
                .await??;
                let ControlResponse::Job { job } = reply else {
                    anyhow::bail!(
                        "refresh job observation refused: {}",
                        serde_json::to_string(&reply)?
                    );
                };
                if !matches!(job.state, JobState::Pending | JobState::Running) {
                    ensure!(job.state == JobState::Succeeded, "refresh failed: {job:?}");
                    return Ok(job);
                }
                changes
                    .changed(until)
                    .await
                    .with_context(|| format!("await refresh job {}", submitted.id))?;
            }
        })
}

fn selected_result(envelope: &Value, index: IndexId) -> Result<Value> {
    ensure!(
        envelope["isError"] != true,
        "scoped read refused: {envelope}"
    );
    let combined = body(envelope)?;
    if combined["schema"] != "airk.combined-read/1" {
        return Ok(combined);
    }
    let members = combined["members"].as_array().context("scope members")?;
    let [member] = members.as_slice() else {
        anyhow::bail!("read escaped its only index: {combined}");
    };
    ensure!(
        member["index_id"] == json!(index)
            && member["is_error"] == false
            && member["outcome"] == "complete",
        "wrong or unavailable member: {combined}"
    );
    member_body(&combined, member)
}

fn scoped_search(
    fixture: &I4Fixture,
    project: &str,
    index: IndexId,
    query: &str,
    prefix: &str,
) -> Result<Value> {
    let read = ok(
        fixture,
        &[
            "--project",
            project,
            "search",
            query,
            "--mode",
            "lexical",
            "--index",
            &index.to_string(),
            "--path-prefix",
            prefix,
        ],
    )?;
    let result = selected_result(&read, index)?;
    ensure!(
        result["execution"]["served_mode"] == "lexical",
        "search mode changed: {result}"
    );
    Ok(result)
}

fn writer_evidence(
    fixture: &I4Fixture,
    project: &str,
    index: IndexId,
    identifier: &str,
    digest: &str,
) -> Result<Value> {
    let search = scoped_search(fixture, project, index, identifier, "exporter/")?;
    let preview_hits = hits(&search)?;
    ensure!(
        search["truncated"] == true
            && matches!(preview_hits.as_slice(), [hit] if hit.citation.path == WRITER
            && hit.citation.content_hash == digest
            && hit.citation.location == (DocumentLocation::Lines { start: 1, end: 40 })
            && hit.citation.start_line == 1
            && hit.citation.end_line == 40
            && hit.truncated
            && hit.text.len() == 768
            && hit.text.lines().nth(8).is_some_and(|line| {
                line.trim() == format!("pub {identifier}: Submission,")
            })),
        "bounded search did not retain the writer declaration and truncation: {search}"
    );

    let publication = &search["publication"];
    let revision = publication["token"].as_str().context("search revision")?;
    // Search stopped at the first occurrence. Read the assignment from the
    // same indexed publication with the same source hash and a one-line budget.
    let reply = ok(
        fixture,
        &[
            "--project",
            project,
            "read",
            WRITER,
            "--start-line",
            "89",
            "--end-line",
            "89",
            "--max-bytes",
            "256",
            "--revision",
            revision,
            "--known-hash",
            digest,
        ],
    )?;
    let line = selected_result(&reply, index)?;
    let line_hits = hits(&line)?;
    ensure!(
        line["read"]["status"] == "content"
            && line["read"]["requested_path"] == WRITER
            && line["read"]["resolved_path"] == WRITER
            && line["read"]["publication"] == *publication
            && line["publication"] == *publication
            && line["truncated"] == false
            && matches!(line_hits.as_slice(), [hit] if hit.citation.path == WRITER
                && hit.citation.content_hash == digest
                && hit.citation.location == (DocumentLocation::Lines { start: 89, end: 89 })
                && hit.citation.start_line == 89
                && hit.citation.end_line == 89
                && !hit.truncated
                && hit.text.trim() == format!("row.push(payout.{identifier}.date().to_string());")),
        "indexed read did not retain the exact writer assignment: {line}"
    );
    Ok(search)
}

fn hits(result: &Value) -> Result<Vec<Hit>> {
    serde_json::from_value(result["hits"].clone()).context("native evidence hits missing")
}

fn status(fixture: &I4Fixture, project: &str, index: IndexId, search: &Value) -> Result<()> {
    let index_text = index.to_string();
    for args in [
        [
            "--project",
            project,
            "index",
            "status",
            "--index",
            &index_text,
        ]
        .as_slice(),
        ["doctor", "--index", &index_text].as_slice(),
    ] {
        let result = selected_result(&ok(fixture, args)?, index)?;
        ensure!(
            result["index_state"] == "available"
                && result["files"] == 2
                && result["publication"]["token"] == search["publication"]["token"],
            "status did not report the expected two-file publication: {result}"
        );
    }
    Ok(())
}

fn agent_refusals(service: &I4Service, index: IndexId) -> Result<()> {
    let index = index.to_string();
    let control = &service.installation().control;
    let mut mcp = http::HttpMcpSession::start_configured(control, &index)?;
    let init = mcp.request(
        1,
        "initialize",
        json!({
            "protocolVersion":"2024-11-05","capabilities":{},
            "clientInfo":{"name":"trim-t02-windows-fixture","version":"1"}
        }),
    )?;
    ensure!(
        init["result"]["protocolVersion"].is_string(),
        "MCP initialize failed: {init}"
    );
    mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let ControlResponse::HttpEndpoint {
        endpoint: Some(endpoint),
        ..
    } = service.request(ControlMethod::HttpEndpoint)?
    else {
        anyhow::bail!("fixture endpoint unavailable");
    };
    let host = format!("127.0.0.1:{}", endpoint.url.port());
    for (id, operation, arguments, mcp_error) in [
        (2, "list_scopes", json!({}), MCP_UNKNOWN),
        (
            3,
            "search_passages",
            json!({"query": "submitted_at", "mode": "lexical"}),
            MCP_UNKNOWN,
        ),
        (
            4,
            "find_code",
            json!({"query": "write_payout_row", "path": "exporter/", "kind": "definition", "limit": 1}),
            SCOPED_UNAVAILABLE,
        ),
    ] {
        let reply = mcp.request(
            id,
            "tools/call",
            json!({"name": operation, "arguments": arguments}),
        )?;
        ensure!(
            reply == json!({"jsonrpc": "2.0", "id": id, "result": reply["result"]}),
            "unexpected MCP response to {operation}: {reply}"
        );
        assert_refusal(&reply["result"], mcp_error)
            .with_context(|| format!("MCP refusal for {operation}"))?;

        // JSON HTTP validates the configured header but only MCP projects it
        // into selection. Name the same index in JSON read arguments as well.
        let mut arguments = arguments;
        if operation != "list_scopes" {
            arguments["index_ids"] = json!([index]);
        }
        let reply = common::block_on(async {
            tokio::time::timeout(
                Duration::from_secs(15),
                json_tool(&host, &index, operation, &arguments),
            )
            .await?
        })?;
        assert_refusal(&reply, SCOPED_UNAVAILABLE)
            .with_context(|| format!("JSON HTTP refusal for {operation}"))?;
    }
    mcp.close()?;
    let hook = service.request(ControlMethod::AgentHookPromptContext {
        cwd: service
            .installation()
            .root
            .to_str()
            .context("fixture hook cwd")?
            .into(),
        profile: None,
        budget_ms: 10,
    })?;
    ensure!(
        matches!(hook, ControlResponse::Failure { code } if code == "scoped_read_unavailable"),
        "native legacy agent hook admitted evidence access"
    );
    Ok(())
}

async fn json_tool(host: &str, index: &str, operation: &str, arguments: &Value) -> Result<Value> {
    let stream = tokio::net::TcpStream::connect(host).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
    let request = hyper::Request::post(format!("/api/v1/tools/{operation}"))
        .header("host", host)
        .header("x-airk-scope", index)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("connection", "close")
        .body(Full::new(Bytes::from(serde_json::to_vec(arguments)?)))?;
    // Poll the connection and response under the caller's single deadline.
    let (result, ()) = tokio::try_join!(
        async move {
            let response = sender.send_request(request).await?;
            ensure!(
                response.status() == hyper::StatusCode::OK,
                "JSON transport error: {}",
                response.status()
            );
            let bytes = Limited::new(response.into_body(), 16 * 1024)
                .collect()
                .await
                .map_err(|error| anyhow::anyhow!("bounded JSON tool response: {error}"))?
                .to_bytes();
            Ok(serde_json::from_slice(&bytes)?)
        },
        async { connection.await.map_err(anyhow::Error::from) },
    )?;
    Ok(result)
}

fn assert_refusal(result: &Value, (code, message): (&str, &str)) -> Result<()> {
    let expected = json!({"error": {"code": code, "message": message}});
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .context("refusal text block")?;
    ensure!(
        serde_json::from_str::<Value>(text)? == expected,
        "wrong refusal text: {result}"
    );
    // Compare the complete result, including outer keys and text-block
    // metadata. An index path or publication cannot hide outside the error.
    ensure!(
        *result
            == json!({
                "content": [{"type": "text", "text": text}],
                "structuredContent": expected,
                "isError": true
            }),
        "unexpected tool refusal envelope: {result}"
    );
    Ok(())
}

#[test]
fn trim_t02_windows_agent_transport_preflight() -> Result<()> {
    use airk_https::http_backend::{OpenHooks, open_factory};
    use airk_mcp::{
        remote::{ReadSessionFactory, ReadSessionPreferences},
        response::ResponseMode,
    };

    let mut names: Vec<_> = airk_mcp::open::agent_catalog()
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "airk_help",
            "find_code",
            "read_document",
            "read_work",
            "related_code",
            "trail_query",
        ]
    );

    const INDEX: &str = "idx_05050505050505050505050505050505";
    common::block_on(async {
        let backend = open_factory(OpenHooks {
            reader: std::sync::Arc::new(|read| {
                Box::pin(async move {
                    match read.tool.as_str() {
                        "list_scopes" => assert!(read.index_names.is_empty()),
                        "search_passages" | "find_code" => assert_eq!(read.index_names, [INDEX]),
                        name => panic!("unexpected JSON read route {name}"),
                    }
                    assert!(read.configured_scope.is_none());
                    ControlResponse::Failure {
                        code: "scoped_read_unavailable".into(),
                    }
                })
            }),
        })()?;
        let session = ReadSessionFactory::default().session(
            backend,
            ReadSessionPreferences {
                response_mode: ResponseMode::Full,
                client: ClientFamily::Unknown,
            },
        );
        for (name, args) in [
            ("list_scopes", json!({})),
            (
                "search_passages",
                json!({"query":"submitted_at", "mode":"lexical", "index_ids":[INDEX]}),
            ),
            (
                "find_code",
                json!({"query":"write_payout_row", "kind":"definition", "index_ids":[INDEX]}),
            ),
        ] {
            let result = session
                .call_read(
                    name.into(),
                    args.as_object().context("arguments")?.clone(),
                    Default::default(),
                )
                .await
                .map_err(|error| anyhow::anyhow!("JSON route {name}: {error:?}"))?;
            assert_refusal(&serde_json::to_value(result)?, SCOPED_UNAVAILABLE)?;
        }
        Ok(())
    })
}

fn owner_positive_control(service: &I4Service, index: IndexId, digest: &str) -> Result<()> {
    let reply = service.request(ControlMethod::ToolsCall {
        tool: "airk_search".into(),
        arguments: json!({"query":"submitted_at", "mode":"lexical", "path_prefix":"exporter/"})
            .as_object()
            .context("owner search arguments")?
            .clone(),
        selection: ToolSelection::Open {
            index_ids: vec![index.to_string()],
            index_set_ids: Vec::new(),
            workspace: None,
        },
        response_mode: ToolResponseMode::Full,
        usage_client: ClientFamily::Cli,
        read_attempt: None,
    })?;
    let ControlResponse::ToolResult { result } = reply else {
        anyhow::bail!(
            "native owner read refused: {}",
            serde_json::to_string(&reply)?
        );
    };
    let result = selected_result(&result, index)?;
    ensure!(
        hits(&result)?
            .iter()
            .any(|hit| hit.citation.path == WRITER && hit.citation.content_hash == digest),
        "native owner lost indexed evidence: {result}"
    );
    Ok(())
}

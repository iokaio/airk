// SPDX-License-Identifier: Apache-2.0
//! Existing leaf deletion already passed on source 224ee433. These cases extend
//! the native fixture to removed ancestors and missing storage; they do not
//! assert that production currently poisons unrelated indexes.
use super::*;

/// The dedicated deletion read: one Project and one of its Indexes. Reads go
/// through a window over exactly these atoms, granted at the service's current
/// catalog revision when the read starts.
async fn deletion_read_grant(
    f: &Fixture,
    project: usize,
    index: usize,
    _nonce: u8,
) -> Result<SessionScope> {
    Ok(SessionScope {
        project_ids: vec![f.projects[project]],
        index_ids: Some(vec![f.indexes[index]]),
    })
}

fn deletion_query() -> Value {
    json!({"query":"boundaryneedle","mode":"lexical","limit":12,"max_bytes":8192,
        "verification":"off","response_mode":"full"})
}

#[tokio::test]
async fn explicit_retirement_allows_fresh_subset_index() -> Result<()> {
    use airk_core::{
        catalog_management::{CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
        catalog_setup::{IndexSetupSelection, SetupStage},
    };
    let mut f = Fixture::new(true)?;
    let mut service = Some(f.start().await?);
    let old = f.registrations[2].clone();
    f.session = deletion_read_grant(&f, 2, 2, 230).await?;
    let mut old_mcp = McpSession::start(&f)?;
    let original = old_mcp.call(1, "airk_search", deletion_query())?;
    ensure!(
        original["result"]["isError"] != true,
        "original index unavailable: {original}"
    );
    f.session = deletion_read_grant(&f, 0, 1, 231).await?;
    let mut healthy = McpSession::start(&f)?;
    let baseline = healthy_deletion_read(&f, &mut healthy, 2).await?;

    let retirement = policy_draft(&f, 232, SourceMutationSelection::RetireIndex).await?;
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    apply_policy(&f, &retirement).await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if ServiceRegistry::open_saved(&f.control)?.project_was_removed(old.binding)? {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "explicit retirement cleanup did not settle"
        );
        changes
            .changed(deadline)
            .await
            .context("waiting for the fresh subset retirement record")?;
    }
    let worker = crate::common::registry::request(
        &f.control,
        ControlMethod::Worker {
            project: old.binding,
        },
    )
    .await?;
    ensure!(
        matches!(worker, ControlResponse::Worker { identity: None, .. }),
        "retired index restarted a worker: {}",
        serde_json::to_string(&worker)?
    );
    f.assert_sources_unchanged()?;
    // U110: no credential is re-checked; `healthy_deletion_read` opens a fresh
    // TCP/TLS connection (same MCP session) after this catalog commit.
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 3).await? == baseline,
        "deleting one index changed the healthy index publication"
    );

    // Reuse only one old source subtree with a distinct storage identity. This
    // exercises ordinary setup, without any inherited child.
    let selected_root = Path::new(&old.root).join("api").canonicalize()?;
    let new_data = f.owner.path().canonicalize()?.join("fresh-api-index");
    let selection = IndexSetupSelection {
        key: policy_key(&f, 233).await?,
        expected_catalog_revision: policy_revision(&f)?,
        name: "Fresh API-only index".into(),
        primary_root: selected_root
            .to_str()
            .context("source is not UTF-8")?
            .into(),
        data_root: new_data.to_str().context("storage is not UTF-8")?.into(),
        collection: "fresh-api-only".into(),
        additional_roots: vec![],
        setup_watch: false,
    };
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogIndexSetupDraft { selection },
    )
    .await?;
    let ControlResponse::CatalogIndexSetupDraft { draft, .. } = response else {
        anyhow::bail!(
            "fresh subset review refused: {}",
            serde_json::to_string(&response)?
        );
    };
    ensure!(!new_data.exists(), "read-only setup review created storage");
    ensure!(
        draft.request.registration.binding != old.binding
            && draft.request.registration.root != old.root
            && draft.request.sources.len() == 1,
        "fresh setup reused the retired backing or old source shape"
    );
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogIndexSetupApply { draft },
    )
    .await?;
    let ControlResponse::CatalogIndexSetupApplied { receipt } = response else {
        anyhow::bail!(
            "fresh subset setup refused: {}",
            serde_json::to_string(&response)?
        );
    };
    receipt.validate()?;
    ensure!(
        receipt.stage == SetupStage::Ready && receipt.index_id != f.indexes[2],
        "fresh independent index did not complete native setup"
    );
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogPage {
            request: CatalogPageRequest {
                kind: CatalogKind::Sources,
                index_id: Some(receipt.index_id),
                project_id: None,
                after: None,
                expected_catalog_revision: Some(receipt.catalog_revision),
                limit: 32,
                max_bytes: MAX_PAGE_BYTES,
            },
        },
    )
    .await?;
    let ControlResponse::CatalogPage { page, .. } = response else {
        anyhow::bail!(
            "fresh subset source observation refused: {}",
            serde_json::to_string(&response)?
        );
    };
    ensure!(
        page.continuation.is_none()
            && page.items.len() == 1
            && matches!(&page.items[0], CatalogItem::Source(source)
            if source.index_id == receipt.index_id && source.enabled && source.owner
            && Path::new(&source.canonical_path) == selected_root),
        "new index did not retain the independently selected source subtree"
    );
    let registry = ServiceRegistry::open_saved(&f.control)?;
    ensure!(
        !registry.is_registered(old.binding)?
            && registry.is_registered(receipt.request.registration.binding)?,
        "fresh setup reactivated the retired index instead of the new one"
    );
    drop(registry);
    f.assert_sources_unchanged()?;
    // Observe the completed setup's source/registration state; the healthy
    // session's named scope is unchanged.
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 4).await? == baseline,
        "fresh overlapping-source setup changed the independent healthy index"
    );
    drop(old_mcp);
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    Ok(())
}

async fn healthy_deletion_read(f: &Fixture, mcp: &mut McpSession, id: u64) -> Result<Value> {
    let query = deletion_query();
    let cli = f.cli("airk_search", &query).await?;
    // U110: the local session holds no grant, but a catalog commit (retirement,
    // setup, cleanup) still closes the gateway's open TCP/TLS connections.
    // Each independent read opens a fresh pinned connection on the same MCP
    // session; a failed read is never replayed.
    mcp.transport.fresh_tcp()?;
    let wire = mcp.call(id, "airk_search", query)?;
    if cli["isError"] == true || wire["result"]["isError"] == true {
        anyhow::bail!(
            "healthy selected member refused at read {id}: CLI={cli}; MCP={wire}; {}",
            deletion_read_diagnostics(f)
        );
    }
    // U110: the MCP read names its index per call; it compares with the same
    // open read through the pipe. The CLI reads the reviewed grant.
    let piped = mcp.pipe(f, "airk_search", &deletion_query()).await?;
    policy_parity(
        "healthy index across unrelated source loss (open pipe/MCP)",
        &piped,
        &wire["result"],
    )?;
    let result = body(&cli)?;
    let members = result["members"]
        .as_array()
        .context("healthy member inventory missing")?;
    let expected = f
        .session
        .index_ids
        .as_ref()
        .filter(|ids| ids.len() == 1)
        .context("healthy grant must select exactly one explicit index")?[0];
    ensure!(
        members.len() == 1 && members[0]["index_id"] == expected.to_string(),
        "healthy read broadened or crossed index scope: {result}"
    );
    let member = member_body(&result, &members[0])?;
    ensure!(
        member["hits"]
            .as_array()
            .is_some_and(|hits| !hits.is_empty()),
        "healthy member evidence missing at read {id}: {member}; {}",
        deletion_read_diagnostics(f)
    );
    // Only the exact retained publication is compared across independent dated reads.
    Ok(
        result["publication_vector"]["members"][0]["publication"]["token"]
            .as_str()
            .context("healthy publication token missing")?
            .into(),
    )
}

fn deletion_read_diagnostics(f: &Fixture) -> String {
    let codes = airk_host::service_logs::recent(&f.control, 32).map(|page| {
        page.records
            .into_iter()
            .map(|record| (record.kind, record.project, record.code))
            .collect::<Vec<_>>()
    });
    let mut detail = format!("recent native diagnostic codes={codes:?}");
    if airk_host::process_diagnostics::directory().is_some() {
        use std::fmt::Write as _;
        let bindings = f.registrations.iter().map(|entry| entry.binding);
        let _ = write!(
            detail,
            "\nfixture backings={:?}",
            bindings.collect::<Vec<_>>()
        );
        if let Ok(stderr) = fs::read_to_string(f.owner.path().join("service.log")) {
            for line in stderr.lines().rev().take(24) {
                let _ = write!(detail, "\n{line}");
            }
        }
    }
    detail
}

// Missing storage is a failed member under Report, not an RPC or whole-union
// failure. Explicit Require still refuses while retaining that same complete A
// outcome. Exercise all three actual read paths without replaying a mutation.
async fn missing_storage_reads(f: &Fixture, mcp: &mut McpSession, first_id: u64) -> Result<()> {
    for (offset, required) in [false, true].into_iter().enumerate() {
        let mut args = deletion_query();
        args["project_ids"] = json!(f.session.project_ids);
        args["member_availability"] = json!(if required { "require" } else { "report" });
        let backend = f.resolve(&f.session).await?;
        let native = native_read(backend.as_ref(), "airk_search", &args).await;
        backend.close();
        backend.shutdown().await?;
        let native = native?;
        let cli = f.cli("airk_search", &args).await?;
        // U110: an open MCP read names its one index and no Project. A
        // one-index open read takes the single-index backend, which has no
        // member availability: combined selectors would be refused
        // `invalid_combined_selection`. Report/Require stays asserted on the
        // native and CLI combined reads; MCP compares in full with the same
        // open read through the pipe.
        let mut open_args = args.clone();
        let fields = open_args.as_object_mut().context("object arguments")?;
        fields.remove("project_ids");
        fields.remove("member_availability");
        let wire = mcp.call(first_id + offset as u64, "airk_search", open_args.clone())?;
        ensure!(
            wire.get("error").is_none() && wire["result"].is_object(),
            "missing storage produced an RPC failure instead of a tool result: {wire}"
        );
        let piped = mcp.pipe(f, "airk_search", &open_args).await?;
        ensure!(
            wire["result"]["isError"] == true && piped["isError"] == true,
            "missing storage open read invented evidence: MCP={wire}; pipe={piped}"
        );
        policy_parity("missing storage native/CLI", &native, &cli)?;
        policy_parity("missing storage open pipe/MCP", &piped, &wire["result"])?;
        for reply in [&native, &cli] {
            ensure!(
                reply.get("isError").is_none_or(Value::is_boolean)
                    && (reply["isError"] == true) == required,
                "missing storage Report/Require outer flag differs: {reply}"
            );
        }
        let value = body(&native)?;
        ensure!(
            value["schema"] == "airk.combined-read/1"
                && value["partial"] == true
                && value["ranking"].as_array().is_some_and(Vec::is_empty),
            "missing storage invented complete or ranked evidence: {value}"
        );
        let members = value["members"]
            .as_array()
            .context("missing storage member inventory absent")?;
        ensure!(
            members.len() == 1
                && members[0]["index_id"] == json!(f.indexes[2])
                && members[0]["outcome"] == "failed"
                && members[0]["is_error"] == true,
            "missing storage omitted or changed selected A: {value}"
        );
        let child = member_body(&value, &members[0])?;
        ensure!(
            child["error"]["code"] == "scoped_connection_unavailable"
                && child["error"]["query_submitted"] == false
                && child["error"]["retryable"] == false,
            "missing storage failed for another reason: {child}"
        );
        let publications = value["publication_vector"]["members"]
            .as_array()
            .context("missing storage publication inventory absent")?;
        ensure!(
            publications.len() == 1
                && publications[0]["index_id"] == json!(f.indexes[2])
                && publications[0]["publication"].is_null(),
            "missing storage invented an A publication: {value}"
        );
        ensure!(
            if required {
                value["error"]["code"] == "member_unavailable"
            } else {
                value["error"].is_null()
            },
            "explicit member availability contract changed: {value}"
        );
    }
    Ok(())
}

async fn request_deletion_shutdown(f: &Fixture) -> Result<()> {
    let response = crate::common::registry::request(&f.control, ControlMethod::Shutdown).await?;
    ensure!(
        !matches!(response, ControlResponse::Failure { .. }),
        "owned service shutdown refused: {}",
        serde_json::to_string(&response)?
    );
    Ok(())
}

async fn stop_deletion_service(f: &Fixture, service: &mut Option<OwnedProcess>) -> Result<()> {
    request_deletion_shutdown(f).await?;
    drop(service.take());
    Ok(())
}

fn delete_owned_source_parent(f: &Fixture, data_lost: bool) -> Result<()> {
    let owner = f.owner.path().canonicalize()?;
    let root = Path::new(&f.registrations[2].root);
    let removed = root.parent().context("nested source parent missing")?;
    ensure!(
        removed.starts_with(&owner)
            && removed != owner
            && !f.control.starts_with(removed)
            && !f.candidate.starts_with(removed),
        "deletion target escaped its isolated fixture"
    );
    ensure!(
        Path::new(&f.registrations[2].data_root).starts_with(removed) == data_lost,
        "fixture storage loss mode differs from planned deletion"
    );
    fs::remove_dir_all(removed)?;
    ensure!(!root.exists(), "fixture did not remove source");
    Ok(())
}

async fn deleted_ancestor_case(data_lost: bool, policy_bearing: bool) -> Result<()> {
    // The existing fixture has three indexes. A=2 and B=1 are the two measured
    // independent indexes; index 0 remains an untouched isolation control.
    let mut f = Fixture::with_runtime_layout(true, 3, false, Some(data_lost))?;
    let mut service = Some(f.start().await?);
    let expected_policy = if policy_bearing {
        let trim = policy_draft(&f, 141, trim_selector()).await?;
        apply_policy(&f, &trim).await?;
        Some(wait_policy(&f).await?)
    } else {
        None
    };
    let healthy_session = deletion_read_grant(&f, 0, 1, 142).await?;
    let affected_session = deletion_read_grant(&f, 2, 2, 143).await?;
    f.session = affected_session.clone();
    let mut affected = McpSession::start(&f)?;
    let warm = affected.call(10, "airk_search", deletion_query())?;
    ensure!(
        warm["result"]["isError"] != true,
        "affected baseline failed: {warm}"
    );
    f.session = healthy_session.clone();
    let mut healthy = McpSession::start(&f)?;
    let baseline = healthy_deletion_read(&f, &mut healthy, 20).await?;

    if data_lost {
        // Windows may deny deleting an open SQLite file. Stop exact owned
        // clients/owners first; do not weaken sharing or use ACL workarounds.
        drop(affected);
        drop(healthy);
        stop_deletion_service(&f, &mut service).await?;
        delete_owned_source_parent(&f, true)?;
    } else {
        delete_owned_source_parent(&f, false)?;
        ensure!(
            healthy_deletion_read(&f, &mut healthy, 30).await? == baseline,
            "warm healthy publication changed after A ancestor removal"
        );
        drop(affected);
        drop(healthy);
        stop_deletion_service(&f, &mut service).await?;
    }

    // Cold startup must preserve B even when A cannot start an evidence worker.
    service = Some(f.start().await?);
    f.session = healthy_session.clone();
    let mut healthy = McpSession::start(&f)?;
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 40).await? == baseline,
        "cold healthy publication changed after A loss"
    );
    if data_lost {
        f.session = affected_session.clone();
        let mut unavailable = McpSession::start(&f)?;
        missing_storage_reads(&f, &mut unavailable, 50).await?;
        drop(unavailable);
        let registry = ServiceRegistry::open_saved(&f.control)?;
        let budget = registry.recovery_budget(
            &f.registrations[2].binding.to_string(),
            airk_cli::runtime_pair::engine_identity_at(&f.candidate)?,
        )?;
        ensure!(
            budget.failures <= 3,
            "missing storage escaped its durable startup circuit: {budget:?}"
        );
        drop(registry);
        f.session = healthy_session.clone();
        // Missing-storage probes can exceed the native header-idle deadline.
        // Open a fresh pinned TLS connection before this independent read while
        // retaining the same MCP session. No failed read is replayed.
        healthy.transport.fresh_tcp()?;
        ensure!(
            healthy_deletion_read(&f, &mut healthy, 60).await? == baseline,
            "healthy member failed after an actual missing-storage admission"
        );
    }

    // A missing ancestor is not the existing positively confirmed missing leaf.
    // Retire deliberately through the metadata owner, without inspecting A's
    // missing Kernel state or manufacturing a worker completion.
    let registration = f.registrations[2].clone();
    ensure!(
        ServiceRegistry::open_saved(&f.control)?.is_registered(registration.binding)?,
        "unproven ancestor absence silently retired the index"
    );
    let retirement = policy_draft(&f, 144, SourceMutationSelection::RetireIndex).await?;
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    apply_policy(&f, &retirement).await?;
    let evidence_method = ControlMethod::CatalogIndexRetirementEvidence {
        index_id: f.indexes[2],
    };
    let native = crate::common::registry::request(&f.control, evidence_method.clone()).await?;
    ensure!(
        policy_rpc_cli(&f, evidence_method).await? == serde_json::to_value(&native)?,
        "explicit retirement transport omitted native evidence"
    );
    let ControlResponse::CatalogIndexRetirementEvidence {
        evidence: Some(evidence),
        ..
    } = native
    else {
        anyhow::bail!("exact native retirement evidence missing");
    };
    evidence.validate()?;
    ensure!(
        evidence.index.tombstone && evidence.index.backing == registration,
        "retirement changed the selected backing"
    );
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let registry = ServiceRegistry::open_saved(&f.control)?;
        let settled = registry.project_was_removed(registration.binding)?;
        ensure!(
            !registry.is_registered(registration.binding)?,
            "retired source became registered again"
        );
        if settled {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "explicit absent-storage cleanup did not settle; policy={policy_bearing}; inspect owned receipts"
        );
        drop(registry);
        // Continuously exercise B while A's asynchronous cleanup is observed.
        ensure!(
            healthy_deletion_read(&f, &mut healthy, 70).await? == baseline,
            "healthy member became unusable during A cleanup"
        );
        changes
            .changed(deadline)
            .await
            .context("waiting for the removed ancestor retirement record")?;
    }
    let registry = ServiceRegistry::open_saved(&f.control)?;
    ensure!(
        !registry
            .pending_project_removals(None, 32)?
            .iter()
            .any(|project| project.binding == registration.binding),
        "completed absent-storage cleanup remained in the error-poll selection"
    );
    if let Some(expected) = expected_policy {
        let current = registry
            .catalog_policy_status(f.indexes[2])?
            .context("absent storage erased permanent policy")?;
        ensure!(
            current.policy == expected.policy && current.job == expected.job,
            "absent-storage cleanup changed policy/job lineage"
        );
    }
    drop(registry);
    let worker = crate::common::registry::request(
        &f.control,
        ControlMethod::Worker {
            project: registration.binding,
        },
    )
    .await?;
    ensure!(
        matches!(worker, ControlResponse::Worker { identity: None, .. }),
        "retirement left or restarted A's evidence worker"
    );
    ensure!(
        !Path::new(&registration.root).exists(),
        "cleanup recreated the removed source ancestor"
    );
    if data_lost {
        ensure!(
            !Path::new(&registration.data_root).exists(),
            "cleanup recreated removed storage to open its quota or capsule"
        );
    }
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 80).await? == baseline,
        "healthy final publication changed"
    );
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    service = Some(f.start().await?);
    f.session = healthy_session;
    let mut healthy = McpSession::start(&f)?;
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 90).await? == baseline,
        "healthy publication failed after retired-A cold restart"
    );
    let worker = crate::common::registry::request(
        &f.control,
        ControlMethod::Worker {
            project: registration.binding,
        },
    )
    .await?;
    ensure!(
        matches!(worker, ControlResponse::Worker { identity: None, .. }),
        "retired missing source restarted after service restart"
    );
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    Ok(())
}

#[tokio::test]
async fn post_p14_removed_source_ancestor_keeps_healthy_cli_mcp_warm_and_cold() -> Result<()> {
    deleted_ancestor_case(false, false).await
}

#[tokio::test]
async fn post_p14_source_and_storage_loss_supports_explicit_retirement() -> Result<()> {
    deleted_ancestor_case(true, false).await
}

#[tokio::test]
async fn post_p14_policy_bearing_missing_storage_settles_without_losing_policy() -> Result<()> {
    deleted_ancestor_case(true, true).await
}

// Uses the real native Index job, never a forged publication or watch event.
#[cfg(feature = "local-inference")]
#[tokio::test]
async fn post_p14_individual_file_removal_keeps_healthy_index_and_reconciles_retained_paths()
-> Result<()> {
    let mut f = Fixture::new(true)?;
    let mut service = Some(f.start().await?);
    let healthy_session = deletion_read_grant(&f, 0, 1, 151).await?;
    let affected_session = deletion_read_grant(&f, 2, 2, 152).await?;
    f.session = healthy_session.clone();
    let mut healthy = McpSession::start(&f)?;
    let before = healthy_deletion_read(&f, &mut healthy, 100).await?;
    let selected = Path::new(&f.registrations[2].root).join("api/policy.md");
    let preserved = Path::new(&f.registrations[2].root).join("impl/policy.md");
    let preserved_bytes = fs::read(&preserved)?;
    fs::remove_file(&selected)?;
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 101).await? == before,
        "warm healthy member changed after A file removal"
    );
    // This shared fixture deliberately starts paused. Ordinary Index work must
    // be explicitly admitted, then drained before restoring that user choice.
    fixture_pause(&f, 2, false).await?;
    fixture_job(&f, 2, airk_core::service::JobKind::Index).await?;
    super::super::retention::pause_quiescent_original(&f, 2).await?;
    f.session = affected_session.clone();
    let mut affected = McpSession::start(&f)?;
    let args = json!({"prefix":"api/","limit":16,"max_bytes":8192,"response_mode":"full"});
    let cli = f.cli("airk_list_files", &args).await?;
    let wire = affected.call(102, "airk_list_files", args.clone())?;
    ensure!(
        cli["isError"] != true && wire["result"]["isError"] != true,
        "surviving A index refused after ordinary reconciliation: {cli}; {wire}"
    );
    let piped = affected.pipe(&f, "airk_list_files", &args).await?;
    policy_parity(
        "removed-file native retained inventory (open pipe/MCP)",
        &piped,
        &wire["result"],
    )?;
    ensure!(
        !serde_json::to_string(&body(&wire["result"])?)?.contains("api/policy.md"),
        "reconciled MCP file inventory still contains removed path"
    );
    ensure!(
        !serde_json::to_string(&body(&cli)?)?.contains("api/policy.md"),
        "reconciled file inventory still contains removed path"
    );
    ensure!(
        ServiceRegistry::open_saved(&f.control)?.is_registered(f.registrations[2].binding)?,
        "a single missing file retired its whole index"
    );
    ensure!(
        fs::read(&preserved)? == preserved_bytes && !selected.exists(),
        "reconciliation changed surviving source bytes or recreated removed file"
    );
    drop(affected);
    f.session = healthy_session.clone();
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 103).await? == before,
        "healthy member changed during A reconciliation"
    );
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    service = Some(f.start().await?);
    let mut healthy = McpSession::start(&f)?;
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 104).await? == before,
        "healthy member changed after cold restart"
    );
    f.session = affected_session;
    let retirement = policy_draft(&f, 153, SourceMutationSelection::RetireIndex).await?;
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    apply_policy(&f, &retirement).await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if ServiceRegistry::open_saved(&f.control)?
            .project_was_removed(f.registrations[2].binding)?
        {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "explicit A retirement did not settle"
        );
        f.session = healthy_session.clone();
        ensure!(
            healthy_deletion_read(&f, &mut healthy, 105).await? == before,
            "healthy member changed during explicit A retirement"
        );
        changes
            .changed(deadline)
            .await
            .context("waiting for the individual file retirement record")?;
    }
    ensure!(
        fs::read(&preserved)? == preserved_bytes,
        "retirement removed surviving source"
    );
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    Ok(())
}

const PREDECESSOR_CURRENT_CREDIT: u64 = 1024 * 1024;

// The plain index no longer leaves a standalone Current journal allowance.
// Retain the predecessor's grant through the quota owner, with the real
// fixture service stopped and the exact selected collection locked.
fn retain_predecessor_current_grant(
    registration: &airk_core::service::ProjectRegistration,
    quota: &airk_store::quota::Quota,
    transaction: [u8; 32],
) -> Result<airk_store::quota::CurrentGrantScope> {
    use airk_store::{quota::CurrentGrantScope, service::collection::Collection};

    let collection = Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?;
    let store = collection.selected_store()?;
    let writer = store.lock()?;
    let scope = CurrentGrantScope {
        collection: registration.collection.clone(),
        incarnation: store
            .service_incarnation()?
            .context("fixture incarnation")?,
        transaction: airk_core::identity::Sha256Digest::from_bytes(transaction),
    };
    let grant = quota.reserve_current(&writer, scope.clone(), PREDECESSOR_CURRENT_CREDIT)?;
    assert_eq!(grant.capacity(), PREDECESSOR_CURRENT_CREDIT);
    Ok(scope)
}

#[tokio::test]
async fn post_p14_missing_collection_settles_ordinary_credit_without_poisoning_healthy_shared_root()
-> Result<()> {
    let mut f = Fixture::with_shared_runtime()?;
    let mut service = Some(f.start().await?);
    let healthy_session = deletion_read_grant(&f, 0, 1, 161).await?;
    f.session = healthy_session.clone();
    let mut healthy = McpSession::start(&f)?;
    let before = healthy_deletion_read(&f, &mut healthy, 110).await?;
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    let registration = f.registrations[2].clone();
    let data = Path::new(&registration.data_root);
    ensure!(
        data == Path::new(&f.registrations[1].data_root),
        "fixture did not share quota root"
    );
    let quota = airk_store::quota::Quota::open_service(data)?;
    retain_predecessor_current_grant(&registration, &quota, [0xa1; 32])?;
    retain_predecessor_current_grant(&f.registrations[1], &quota, [0xb2; 32])?;
    let grants = data.join(".quota-1.4/current-grants");
    let inventory = |collection: &str| -> Result<Vec<(PathBuf, Vec<u8>)>> {
        let mut rows = Vec::new();
        for entry in fs::read_dir(&grants)? {
            let path = entry?.path();
            let bytes = fs::read(&path)?;
            let body: Value = serde_json::from_slice(&bytes)?;
            if body["scope"]["collection"] == collection {
                rows.push((path, bytes));
            }
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(rows)
    };
    let a_rows = inventory(&registration.collection)?;
    ensure!(
        a_rows.len() == 1,
        "fixture did not retain the retired collection's single durable allowance"
    );
    let b_rows = inventory(&f.registrations[1].collection)?;
    ensure!(
        b_rows.len() == 1,
        "fixture did not retain the healthy collection's single durable allowance"
    );
    let previous_policy = quota.policy()?;
    let capacity = quota.status()?;
    let mut constrained = previous_policy.clone();
    constrained.root_bytes = capacity.used_bytes + capacity.reserved_bytes + 128;
    quota.configure_if_current(constrained, Some(&previous_policy))?;
    ensure!(
        quota.reserve(&f.registrations[1].collection, 4096).is_err(),
        "ordinary writer consumed unavailable prepaid allowance"
    );
    let logical = data.join("collections-1.4").join(&registration.collection);
    let owner = f.owner.path().canonicalize()?;
    ensure!(
        logical.starts_with(&owner) && logical != data && !f.control.starts_with(&logical),
        "selected collection deletion escaped fixture"
    );
    fs::remove_dir_all(&logical)?;
    service = Some(f.start().await?);
    let mut healthy = McpSession::start(&f)?;
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 111).await? == before,
        "cold shared-root healthy member changed after A storage loss"
    );
    let retirement = policy_draft(&f, 162, SourceMutationSelection::RetireIndex).await?;
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    apply_policy(&f, &retirement).await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let registry = ServiceRegistry::open_saved(&f.control)?;
        if registry.project_was_removed(registration.binding)? {
            ensure!(
                !registry
                    .pending_project_removals(None, 32)?
                    .iter()
                    .any(|p| p.binding == registration.binding),
                "settled shared-root removal remained selected for cleanup"
            );
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "shared-root credit settlement did not finish"
        );
        drop(registry);
        ensure!(
            healthy_deletion_read(&f, &mut healthy, 112).await? == before,
            "healthy B failed while exact A credit settled"
        );
        changes
            .changed(deadline)
            .await
            .context("waiting for the shared root retirement record")?;
    }
    ensure!(
        inventory(&registration.collection)?.is_empty(),
        "disposed A durable grants leaked"
    );
    ensure!(
        inventory(&f.registrations[1].collection)? == b_rows,
        "A cleanup changed B grant identity/bytes"
    );
    let paid_b = quota.reserve(&f.registrations[1].collection, 4096)?;
    paid_b.charge(4096)?;
    drop(paid_b);
    ensure!(
        !logical.exists(),
        "cleanup recreated missing logical collection"
    );
    f.assert_sources_unchanged()?;
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    service = Some(f.start().await?);
    f.session = healthy_session;
    let mut healthy = McpSession::start(&f)?;
    ensure!(
        healthy_deletion_read(&f, &mut healthy, 113).await? == before,
        "healthy B failed after settled A restart"
    );
    let worker = crate::common::registry::request(
        &f.control,
        ControlMethod::Worker {
            project: registration.binding,
        },
    )
    .await?;
    ensure!(
        matches!(worker, ControlResponse::Worker { identity: None, .. }),
        "retired A evidence worker restarted"
    );
    drop(healthy);
    stop_deletion_service(&f, &mut service).await?;
    Ok(())
}

// Seed one independent ordinary-credit record through its existing quota
// owner. Hold no writer or lifecycle lock while the service observes it.
#[cfg(feature = "local-inference")]
struct RetainedOrdinaryCredit {
    registration: airk_core::service::ProjectRegistration,
    scope: airk_store::quota::CurrentGrantScope,
    path: PathBuf,
    bytes: Vec<u8>,
}

#[cfg(feature = "local-inference")]
impl RetainedOrdinaryCredit {
    fn retain(registration: &airk_core::service::ProjectRegistration) -> Result<Self> {
        let quota = airk_store::quota::Quota::open_service(Path::new(&registration.data_root))?;
        let scope = retain_predecessor_current_grant(registration, &quota, [0xb3; 32])?;
        let mut records =
            fs::read_dir(Path::new(&registration.data_root).join(".quota-1.4/current-grants"))?;
        let path = records
            .next()
            .context("seeded ordinary grant is missing")??
            .path();
        ensure!(
            records.next().is_none(),
            "expected only the seeded ordinary grant"
        );
        let bytes = fs::read(&path)?;
        let record: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            record["version"] == 1
                && record["scope"] == serde_json::to_value(&scope)?
                && record.get("allocation").is_none()
                && record["bytes"] == PREDECESSOR_CURRENT_CREDIT,
            "seeded grant is not the standalone ordinary credit"
        );
        Ok(Self {
            registration: registration.clone(),
            scope,
            path,
            bytes,
        })
    }

    fn require_original_record(&self) -> Result<()> {
        ensure!(
            fs::symlink_metadata(&self.path)?.is_file() && fs::read(&self.path)? == self.bytes,
            "the original ordinary grant changed at {}",
            self.path.display()
        );
        Ok(())
    }

    fn require_only_credit(&self, fixture: &Fixture, destination: &str) -> Result<()> {
        self.require_original_record()?;
        let registration = &self.registration;
        let data = Path::new(&registration.data_root).canonicalize()?;
        let owner = fixture.owner.path().canonicalize()?;
        ensure!(
            data != owner && data.starts_with(&owner),
            "the quota must belong to this fixture's private data root"
        );
        let quota = airk_store::quota::Quota::open_service(&data)?;
        let collection = airk_store::service::collection::Collection::existing(
            &data,
            &registration.root,
            &registration.collection,
        )?;
        let store = collection.selected_store()?;
        let writer = store.lock()?;
        let grants = quota.current_grants(&writer)?;
        ensure!(
            grants.len() == 1
                && grants[0].scope() == &self.scope
                && grants[0].capacity() == PREDECESSOR_CURRENT_CREDIT,
            "the exact original ordinary credit changed"
        );
        let ledger = data.join(".quota-1.4/reservations");
        let mut observed = Vec::new();
        for entry in fs::read_dir(&ledger)?.take(8) {
            let entry = entry?;
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "lease")
            {
                continue;
            }
            ensure!(
                entry.file_type()?.is_file() && entry.metadata()?.len() <= 1024,
                "invalid regular record in the fixture"
            );
            let record: Value = serde_json::from_slice(&fs::read(&path)?)?;
            let scope = record["collection"]
                .as_str()
                .context("regular record collection")?;
            ensure!(
                scope == registration.collection || scope == destination,
                "regular record belongs to an unrelated collection: {record}"
            );
            let lease = match fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path.with_extension("lease"))
            {
                Ok(lease) => match lease.try_lock() {
                    Ok(()) => "unheld",
                    Err(std::fs::TryLockError::WouldBlock) => "held",
                    Err(error) => return Err(error.into()),
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => "missing",
                Err(error) => return Err(error.into()),
            };
            observed.push(json!({"file": entry.file_name().to_string_lossy(),
                "collection":scope,"bytes":record["bytes"],"lease":lease}));
        }
        if !observed.is_empty() {
            eprintln!(
                "ordinary quota before owner sweep at {}: {observed:?}",
                data.display()
            );
        }
        // Best-effort usage writers can leave unlocked records for the next
        // quota-owner observation. That observation must reclaim every dead record.
        let status = quota.status()?;
        let remaining = fs::read_dir(&ledger)?
            .take(8)
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        ensure!(
            status.root == data
                && status.active_reservations == 1
                && status.reserved_bytes == PREDECESSOR_CURRENT_CREDIT
                && status
                    .collections
                    .get(&registration.collection)
                    .is_some_and(|quota| quota.reserved_bytes == PREDECESSOR_CURRENT_CREDIT)
                && remaining.is_empty(),
            "excess quota after owner sweep: status={status:?}; records={remaining:?}"
        );
        if !observed.is_empty() {
            eprintln!(
                "ordinary quota after owner sweep at {}: active={}, reserved_bytes={}, regular_records={}",
                data.display(),
                status.active_reservations,
                status.reserved_bytes,
                remaining.len()
            );
        }
        Ok(())
    }
}

#[cfg(feature = "local-inference")]
#[test]
fn quota_owner_reaps_an_unheld_best_effort_reservation() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let registration = &fixture.registrations[2];
    let credit = RetainedOrdinaryCredit::retain(registration)?;
    let data = Path::new(&registration.data_root);
    let quota = airk_store::quota::Quota::open_service(data)?;
    let control = data.join(".quota-1.4");
    let regular_files = || -> Result<Vec<_>> {
        let mut files = fs::read_dir(control.join("reservations"))?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        files.sort();
        Ok(files)
    };

    let reservation =
        quota.try_reserve(&registration.collection, 16_384, Duration::from_secs(2))?;
    let record_and_lease = regular_files()?;
    ensure!(
        record_and_lease.len() == 2
            && Path::new(&record_and_lease[0]).with_extension("lease")
                == Path::new(&record_and_lease[1]),
        "expected the actual reservation and its lease: {record_and_lease:?}"
    );
    // Model the busy ledger seen by a best-effort writer on drop. Keep the
    // owner lock held until that bounded destructor has returned.
    let ledger = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(control.join("ledger.lock"))?;
    ledger.try_lock()?;
    drop(reservation);
    drop(ledger);
    assert_eq!(regular_files()?, record_and_lease);

    credit.require_only_credit(&fixture, &registration.collection)?;
    assert!(regular_files()?.is_empty());
    Ok(())
}

async fn union_apply(
    f: &Fixture,
    nonce: u8,
    operation: airk_core::catalog_management::CatalogOperation,
) -> Result<()> {
    let request = airk_core::catalog_management::CatalogRequest {
        caller: Incarnation::from_bytes([219; 16]),
        key: policy_key(f, nonce).await?,
        expected_catalog_revision: policy_revision(f)?,
        operation,
    };
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogPreview {
            request: request.clone(),
        },
    )
    .await?;
    let ControlResponse::CatalogPreview {
        preview,
        preview_digest,
    } = response
    else {
        anyhow::bail!(
            "union metadata preview refused: {}",
            serde_json::to_string(&response)?
        );
    };
    ensure!(
        preview.identity()? == preview_digest,
        "union preview identity differs"
    );
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogApply {
            request,
            preview_digest,
        },
    )
    .await?;
    ensure!(
        matches!(response, ControlResponse::CatalogApplied { .. }),
        "union metadata apply refused: {}",
        serde_json::to_string(&response)?
    );
    Ok(())
}

async fn deletion_default_union(f: &mut Fixture) -> Result<()> {
    use airk_core::catalog_management::{CatalogEntity, CatalogItem};
    // Project2 already owns A. Add B with its real existing api-only scope;
    // Project0/index0 never becomes part of this default reviewed union.
    let mut registry = ServiceRegistry::open_saved(&f.control)?;
    let Some(CatalogItem::Membership(mut membership)) = registry
        .catalog_detail(
            &CatalogEntity::Membership {
                project_id: f.projects[0],
                index_id: f.indexes[1],
            },
            Some(policy_revision(f)?),
        )?
        .item
    else {
        anyhow::bail!("existing B membership absent");
    };
    let Some(CatalogItem::Project(project)) = registry
        .catalog_detail(
            &CatalogEntity::Project { id: f.projects[2] },
            Some(policy_revision(f)?),
        )?
        .item
    else {
        anyhow::bail!("affected Project absent");
    };
    drop(registry);
    membership.project_id = f.projects[2];
    membership.revision = airk_core::index_catalog::CatalogRevision::INITIAL;
    union_apply(
        f,
        220,
        CatalogOperation::SetMembership {
            membership,
            expected_scope_revision: project.scope_revision,
            expected_membership_revision: None,
        },
    )
    .await?;
    union_apply(
        f,
        221,
        CatalogOperation::SetProjectDefaults {
            project_id: project.id,
            expected_defaults_revision: project.defaults_revision,
            index_ids: vec![f.indexes[1], f.indexes[2]],
        },
    )
    .await?;
    // The default union: every Index the Project now holds (B and A), read
    // through a window over the Project's current memberships.
    let selected: std::collections::BTreeSet<_> =
        f.member_indexes(&[project.id]).await?.into_iter().collect();
    ensure!(
        selected == [f.indexes[1], f.indexes[2]].into_iter().collect(),
        "default union broadened or omitted a member: {selected:?}"
    );
    f.session.project_ids = vec![project.id];
    f.session.index_ids = None;
    Ok(())
}

fn union_member(value: &Value, index: IndexId) -> Result<&Value> {
    value["members"]
        .as_array()
        .context("union members absent")?
        .iter()
        .find(|member| member["index_id"] == json!(index))
        .context("selected union member omitted")
}

fn union_healthy_identity(value: &Value, index: IndexId) -> Result<Value> {
    let member = union_member(value, index)?;
    ensure!(
        member["outcome"] == "complete" && member["is_error"] == false,
        "healthy member did not complete: {value}"
    );
    let materialized = member_body(value, member)?;
    let hits = materialized["hits"]
        .as_array()
        .context("healthy hits absent")?;
    ensure!(
        !hits.is_empty(),
        "healthy union returned no evidence: {value}"
    );
    let publications = value["publication_vector"]["members"]
        .as_array()
        .context("union publication inventory absent")?;
    let publication = publications
        .iter()
        .find(|entry| entry["index_id"] == json!(index))
        .context("healthy publication omitted")?;
    ensure!(
        publication["publication"]["token"].is_string(),
        "healthy publication token absent"
    );
    // Verification receipts are dated observations. Retained hits and the exact
    // publication are literal across modes; full replies are compared separately.
    Ok(json!({"token":publication["publication"]["token"], "hits":hits}))
}

async fn union_read(
    f: &Fixture,
    mcp: &mut McpSession,
    id: u64,
    mode: &str,
    require_members: bool,
) -> Result<Value> {
    let mut args = json!({"query":"boundaryneedle","mode":"lexical","limit":12,
        "max_bytes":16384,"response_mode":"full","verification":mode});
    // Off forbids all verification budgets in the canonical native catalog.
    // Report/Require retain the originally bounded verification workload.
    if mode != "off" {
        args["verification_max_sources"] = json!(8);
        args["verification_max_bytes"] = json!(32768);
        args["verification_deadline_ms"] = json!(4000);
    }
    if require_members {
        args["member_availability"] = json!("require");
    }
    // This selector enables the public availability input. The combined session
    // still freezes precisely this one Project and leaves index_ids absent.
    args["project_ids"] = json!(f.session.project_ids);
    let (native, cli) = f.session_read_pair("airk_search", &args).await?;
    // U110: the MCP read names the union's two indexes (read whole), not the
    // Project; it compares with the same open read through the pipe.
    let mut open_args = args.clone();
    open_args
        .as_object_mut()
        .context("object arguments")?
        .remove("project_ids");
    // A fresh pinned connection per independent read (same MCP session).
    mcp.transport.fresh_tcp()?;
    let wire = mcp.call(id, "airk_search", open_args.clone())?;
    ensure!(
        wire.get("error").is_none() && wire["result"].is_object(),
        "union MCP transport failed: {wire}"
    );
    let piped = mcp.pipe(f, "airk_search", &open_args).await?;
    for response in [&native, &cli, &wire["result"], &piped] {
        ensure!(
            response.get("isError").is_none_or(Value::is_boolean),
            "malformed union transport error flag: {response}"
        );
    }
    ensure!(
        native.get("isError") == cli.get("isError")
            && piped.get("isError") == wire["result"].get("isError"),
        "union error flags differ: native={native};CLI={cli};pipe={piped};MCP={wire}"
    );
    policy_parity("default union native/CLI", &native, &cli)?;
    policy_parity("default union open pipe/MCP", &piped, &wire["result"])?;
    let value = body(&native)?;
    let members = value["members"]
        .as_array()
        .with_context(|| format!("union members absent; complete bounded native body: {value}"))?;
    let ids: std::collections::BTreeSet<_> = members
        .iter()
        .map(|member| serde_json::from_value::<IndexId>(member["index_id"].clone()))
        .collect::<std::result::Result<_, _>>()?;
    ensure!(
        members.len() == 2 && ids == [f.indexes[1], f.indexes[2]].into_iter().collect(),
        "default selected union broadened or silently omitted A: {value}"
    );
    Ok(
        json!({"is_error": native.get("isError").cloned().unwrap_or(json!(false)),
        "value":value}),
    )
}

async fn union_loss_observations(
    f: &Fixture,
    mcp: &mut McpSession,
    expected_b: &Value,
    data_lost: bool,
    start_id: u64,
) -> Result<()> {
    for (offset, (mode, require_members)) in [
        ("off", false),
        ("report", false),
        ("require", false),
        ("off", true),
    ]
    .into_iter()
    .enumerate()
    {
        let observed = union_read(f, mcp, start_id + offset as u64, mode, require_members).await?;
        let value = &observed["value"];
        ensure!(
            union_healthy_identity(value, f.indexes[1])? == *expected_b,
            "healthy B publication/hits changed within default union: {value}"
        );
        let a = union_member(value, f.indexes[2])?;
        let a_body = member_body(value, a)?;
        if data_lost {
            ensure!(
                a["outcome"] == "failed" && a["is_error"] == true,
                "missing-storage A was omitted, unqueried or invented as complete: {value}"
            );
            assert_eq!(
                a_body["error"],
                json!({
                    "code": "worker_start_exhausted",
                    "message": "Review the project worker startup log, then use Restart project to retry.",
                    "query_submitted": false,
                    "retryable": false,
                }),
                "the preconditioned missing-storage circuit must refuse before submission"
            );
            ensure!(
                value["partial"] == true,
                "missing A failure not disclosed: {value}"
            );
            if require_members {
                ensure!(
                    observed["is_error"] == true && value["error"]["code"] == "member_unavailable",
                    "explicit strict member availability hid failure: {value}"
                );
            } else if mode != "require" {
                ensure!(
                    observed["is_error"] == false,
                    "default Report discarded healthy union evidence: {value}"
                );
            }
        } else if mode == "off" {
            ensure!(
                a["outcome"] == "complete" && observed["is_error"] == false,
                "source-only loss should preserve retained evidence with verification Off: {value}"
            );
        } else {
            ensure!(
                a_body["source_verification"].is_object()
                    && a_body["source_verification"]["requirements_satisfied"] != true
                    && a_body["source_verification"]["status"] != "verified",
                "removed ancestor was claimed verified-current or uncertainty omitted: {a_body}"
            );
            if mode == "require" {
                ensure!(
                    observed["is_error"] == true,
                    "Require accepted unavailable A source: {value}"
                );
            } else {
                ensure!(
                    observed["is_error"] == false,
                    "source Report discarded healthy retained evidence: {value}"
                );
            }
        }
    }
    Ok(())
}

async fn deleted_default_union_case(data_lost: bool) -> Result<()> {
    let mut f = Fixture::with_runtime_layout(true, 3, false, Some(data_lost))?;
    let mut service = Some(f.start().await?);
    deletion_default_union(&mut f).await?;
    let frozen_session = f.session.clone();
    let frozen_revision = policy_revision(&f)?;
    let b_source = Path::new(&f.registrations[1].root).join("api/policy.md");
    let b_bytes = fs::read(&b_source)?;
    // U110: the default union's two indexes, named on every MCP read.
    let union_scope = http::Scope::indexes([f.indexes[1], f.indexes[2]]);
    let mut mcp = McpSession::start_scope(&f, union_scope.clone())?;
    let before = union_read(&f, &mut mcp, 200, "off", false).await?;
    ensure!(
        before["is_error"] == false,
        "default union baseline failed: {before}"
    );
    let expected_b = union_healthy_identity(&before["value"], f.indexes[1])?;
    ensure!(
        union_member(&before["value"], f.indexes[2])?["outcome"] == "complete",
        "affected A never had real baseline evidence: {before}"
    );
    let warm_window = f.session_window().await?;
    if data_lost {
        drop(mcp);
        stop_deletion_service(&f, &mut service).await?;
        delete_owned_source_parent(&f, true)?;
        // Reads through separate transports can advance the missing backing's
        // start circuit between observations. Compare full replies with both
        // transports observing the same durable terminal state. The dedicated
        // missing-storage case still exercises live failed startup accounting.
        let backing = f.registrations[2].binding.to_string();
        let engine = airk_cli::runtime_pair::engine_identity_at(&f.candidate)?;
        let namespace = ServiceRegistry::open_saved(&f.control)?.incarnation()?;
        let mut registry = ServiceRegistry::open(&f.control, namespace)?;
        assert_eq!(registry.recovery_budget(&backing, engine)?.failures, 0);
        for attempt in 1..=3 {
            let budget = registry.recovery_failed(&backing, engine, attempt)?;
            assert_eq!(budget.failures, attempt as u32);
        }
    } else {
        delete_owned_source_parent(&f, false)?;
        union_loss_observations(&f, &mut mcp, &expected_b, false, 210).await?;
        drop(mcp);
        stop_deletion_service(&f, &mut service).await?;
    }
    service = Some(f.start().await?);
    // Restart removed every old lease. The cached session's first W2 must
    // identify the new incarnation before opening its replacement.
    let cold_window = f.session_window().await?;
    ensure!(warm_window.service_instance != cold_window.service_instance);
    ensure!(warm_window.window_id != cold_window.window_id);
    let mut evidence = Vec::new();
    for entry in fs::read_dir(pipe::renewal_receipt_directory(&warm_window)?)? {
        let receipt: Value = serde_json::from_slice(&fs::read(entry?.path())?)?;
        if receipt["renewal_purpose"] == "cached_session" {
            evidence.push(receipt);
        }
    }
    ensure!(
        evidence.len() == 1,
        "expected one W2 at the cold boundary: {evidence:?}"
    );
    let refusal = &evidence[0];
    assert_eq!(
        refusal["reason"],
        json!({"status":"failure","code":"service_instance_changed"})
    );
    assert_eq!(
        refusal["service_instance_at_open"],
        json!(warm_window.service_instance)
    );
    assert_eq!(
        refusal["service_instance_after_refusal"],
        json!(cold_window.service_instance)
    );
    let mut mcp = McpSession::start_scope(&f, union_scope)?;
    union_loss_observations(&f, &mut mcp, &expected_b, data_lost, 220).await?;
    ensure!(
        f.session == frozen_session && f.session.index_ids.is_none(),
        "deletion test changed or narrowed the reviewed default union"
    );
    ensure!(
        policy_revision(&f)? == frozen_revision,
        "deletion changed catalog authority without explicit review"
    );
    ensure!(
        fs::read(&b_source)? == b_bytes,
        "union read changed healthy source bytes"
    );
    ensure!(
        ServiceRegistry::open_saved(&f.control)?.is_registered(f.registrations[2].binding)?,
        "source absence implicitly retired A"
    );
    drop(mcp);
    retire_default_union_and_review_same_project(&mut f, &expected_b).await?;
    stop_deletion_service(&f, &mut service).await?;
    Ok(())
}

#[tokio::test]
async fn post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss()
-> Result<()> {
    deleted_default_union_case(false).await
}

#[tokio::test]
async fn post_p14_default_project_union_preserves_healthy_member_after_source_and_storage_loss()
-> Result<()> {
    deleted_default_union_case(true).await
}

fn retired_union_refusal(reply: &Value, window: &pipe::Window) -> Result<()> {
    ensure!(
        reply["isError"] == true,
        "old default union unexpectedly succeeded: {reply}"
    );
    let value = body(reply)?;
    ensure!(
        matches!(
            value["error"]["code"].as_str(),
            Some("combined_scope_unavailable" | "combined_scope_expired")
        ) && value["error"]["retryable"] == false
            && value["error"]["query_replay_safe"] == false
            && value["requested_scope"]["confirmed"] == false
            && value["requested_scope"]["selection"]
                == json!({"window_scope_selection":window.selection,
                    "scope_identity":window.scope_identity}),
        "old default union failed for an unexpected reason: {value}"
    );
    Ok(())
}

async fn retire_and_check_fixed_window(
    f: &Fixture,
    old_window: &pipe::Window,
    project_before: &airk_core::index_catalog::QueryProject,
) -> Result<Value> {
    use airk_core::catalog_management::CatalogItem;
    let retirement = policy_draft(f, 223, SourceMutationSelection::RetireIndex).await?;
    let expected_scope_revision = project_before.scope_revision.next()?;
    let expected_defaults_revision = project_before.defaults_revision.next()?;
    ensure!(retirement.preview.before.iter().any(|item|matches!(item,CatalogItem::Membership(value) if value.project_id==f.projects[2] && value.index_id==f.indexes[2])),
        "Retire review omitted the current A membership");
    ensure!(
        retirement
            .preview
            .after
            .iter()
            .any(|item| matches!(item,CatalogItem::Project(value)
        if value.id==f.projects[2] && value.default_indexes==vec![f.indexes[1]]
        && value.scope_revision==expected_scope_revision
        && value.defaults_revision==expected_defaults_revision)),
        "Retire review omitted the resulting same-Project default scope"
    );
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    apply_policy(f, &retirement).await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let registry = ServiceRegistry::open_saved(&f.control)?;
        if registry.project_was_removed(f.registrations[2].binding)? {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "default-union A physical cleanup did not settle"
        );
        drop(registry);
        changes
            .changed(deadline)
            .await
            .context("awaiting the retired Index's exact Store removal record")?;
    }
    // A restrictive catalog change expires the OLD exact window selection. Do
    // not silently shrink it, reuse its transport, or convert this into a
    // healthy read.
    let args = deletion_query();
    let fixed = pipe::PipeTools::window(&f.control, old_window.clone());
    if let Some(native) = old_authority_reply(fixed.as_ref(), "airk_search", &args).await? {
        retired_union_refusal(&native, old_window)?;
    }
    // The CLI session route under the old window cannot construct the old
    // scoped backend either. Its documented setup refusal is a terminal code
    // on stderr, not a reduced evidence reply.
    let mut command = Ctl::new();
    command
        .window(old_window.clone())
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args(["tools", "call", "airk_search", "--args"])
        .arg(args.to_string());
    let output = tokio::task::spawn_blocking(move || {
        read_retry::once_until(&command, Instant::now() + Duration::from_secs(60))
    })
    .await??;
    ensure!(
        output.status.code() == Some(1)
            && output.stdout.is_empty()
            && String::from_utf8_lossy(&output.stderr).contains("scoped_read_unavailable"),
        "old CLI scope failed unexpectedly: exit={:?};stdout={};stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(args)
}

async fn retire_default_union_and_review_same_project(
    f: &mut Fixture,
    expected_b: &Value,
) -> Result<()> {
    use airk_core::catalog_management::{CatalogEntity, CatalogItem};
    let old_session = f.session.clone();
    let old_window = f.session_window().await?;
    let mut registry = ServiceRegistry::open_saved(&f.control)?;
    let project_before = registry
        .catalog_detail(
            &CatalogEntity::Project { id: f.projects[2] },
            Some(policy_revision(f)?),
        )?
        .item
        .context("default Project absent")?;
    drop(registry);
    let CatalogItem::Project(project_before) = project_before else {
        anyhow::bail!("default Project kind changed");
    };
    let b_path = Path::new(&f.registrations[1].root).join("api/policy.md");
    let b_source = fs::read(&b_path)?;
    // W2 owns the original lease across the catalog mutation and physical cleanup.
    // W4 stays fixed so the two reads must see the restrictive fence.
    let args = pipe::while_owned(
        &f.control,
        &old_window,
        retire_and_check_fixed_window(f, &old_window, &project_before),
    )
    .await?;
    let mut registry = ServiceRegistry::open_saved(&f.control)?;
    let detail = registry.catalog_detail(&CatalogEntity::Project { id: f.projects[2] }, None)?;
    ensure!(
        matches!(detail.item,Some(CatalogItem::Project(value)) if value.default_indexes==vec![f.indexes[1]]),
        "A survived in current same-Project defaults after cleanup"
    );
    ensure!(
        registry
            .catalog_detail(
                &CatalogEntity::Membership {
                    project_id: f.projects[2],
                    index_id: f.indexes[2]
                },
                None
            )?
            .item
            .is_none(),
        "A survived in current Project membership after cleanup"
    );
    drop(registry);
    // A NEW window over the SAME default Project selector (fresh W4 at the
    // current revision). No index_ids=B convenience subset is named.
    let current = f.member_indexes(&old_session.project_ids).await?;
    ensure!(
        current == vec![f.indexes[1]],
        "fresh default selection retained A or lost B: {current:?}"
    );
    ensure!(
        f.session.project_ids == old_session.project_ids && f.session.index_ids.is_none(),
        "cleanup test narrowed the default Project selection"
    );
    let (native, cli) = f.session_read_pair("airk_search", &args).await?;
    // U110: MCP names the surviving index B per call (read whole).
    let mut fresh = McpSession::start_scope(f, http::Scope::indexes([f.indexes[1]]))?;
    let wire = fresh.call(241, "airk_search", args.clone())?;
    let piped = fresh.pipe(f, "airk_search", &args).await?;
    ensure!(
        wire.get("error").is_none() && wire["result"].is_object(),
        "fresh default MCP transport failed: {wire}"
    );
    for value in [&native, &cli, &wire["result"], &piped] {
        ensure!(
            value
                .get("isError")
                .is_none_or(|flag| flag == &json!(false)),
            "fresh default evidence failed: {value}; {}",
            deletion_read_diagnostics(f)
        );
    }
    policy_parity(
        "fresh same-default Project native/CLI after A cleanup",
        &native,
        &cli,
    )?;
    policy_parity(
        "fresh open pipe/MCP of B after A cleanup",
        &piped,
        &wire["result"],
    )?;
    let value = body(&native)?;
    let members = value["members"]
        .as_array()
        .context("fresh default member inventory absent")?;
    ensure!(
        members.len() == 1 && members[0]["index_id"] == json!(f.indexes[1]),
        "fresh default Project retained A: {value}"
    );
    ensure!(
        union_healthy_identity(&value, f.indexes[1])? == *expected_b,
        "A cleanup changed B publication/hits: {value}"
    );
    ensure!(
        fs::read(b_path)? == b_source,
        "A retirement/cleanup changed healthy B source bytes"
    );
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
async fn published_sibling_search(f: &Fixture) -> Result<Value> {
    let index = f.indexes[1].to_string();
    let (exit, stdout, stderr) = airkctl_full(
        f,
        &[
            "--output=json",
            "search",
            "boundaryneedle",
            "--index",
            &index,
            "--mode",
            "lexical",
            "--limit",
            "4",
        ],
    )
    .await?;
    ensure!(exit == 0, "sibling search refused: {stderr} {stdout}");
    let observed = body(&serde_json::from_str(&stdout)?)?;
    ensure!(
        observed["publication"]["token"].is_string()
            && observed["hits"]
                .as_array()
                .is_some_and(|hits| !hits.is_empty()),
        "sibling search did not read indexed evidence: {observed}"
    );
    Ok(json!({"publication":observed["publication"],"hits":observed["hits"]}))
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[tokio::test]
async fn registry_projects_and_setup_draft_during_retirement_restart() -> Result<()> {
    use airk_core::catalog_management::{CatalogOperation, CatalogRequest};
    use airk_core::catalog_setup::IndexSetupSelection;
    use airk_core::service::RequestKey;

    let f = Fixture::with_agent_code(true, false)?;
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([201; 16]));
    let caller = Incarnation::from_bytes([202; 16]);
    let namespace = ServiceRegistry::open_saved(&f.control)?.incarnation()?;
    let mut registry = ServiceRegistry::open(&f.control, namespace)?;
    let (_, epoch) = registry.saved_request_epoch()?;
    let mut revision = registry
        .catalog_state()?
        .context("fixture catalog absent")?
        .revision;
    let mut definition_revision = CatalogRevision::INITIAL;
    for n in 0_u128..250 {
        let request = CatalogRequest {
            caller,
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes((n + 1000).to_be_bytes()),
            },
            expected_catalog_revision: revision,
            operation: if n == 0 {
                CatalogOperation::CreateProject {
                    id: project,
                    name: "Registry fixture".into(),
                }
            } else {
                CatalogOperation::RenameProject {
                    id: project,
                    expected_definition_revision: definition_revision,
                    name: format!("Registry fixture {n}"),
                }
            },
        };
        let review = registry.catalog_preview(&request)?;
        revision = registry
            .catalog_apply(&request, review.identity()?)?
            .catalog_revision;
        if n > 0 {
            definition_revision = definition_revision.next()?;
        }
    }
    drop(registry);

    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};

    let stop = |mut process: OwnedProcess| {
        tokio::task::spawn_blocking(move || -> Result<()> {
            // This handle remains owned through the full controlled service drain.
            let result = unsafe { WaitForSingleObject(process.child.as_raw_handle(), 90_000) };
            ensure!(
                result == WAIT_OBJECT_0,
                "fixture service did not exit on request: {result}"
            );
            ensure!(
                process.child.wait()?.success(),
                "fixture service exited unsuccessfully"
            );
            Ok(())
        })
    };

    let service = f.start().await?;
    let healthy_before = published_sibling_search(&f).await?;
    let base = f.owner.path().canonicalize()?;
    let source = base.join("disposable-source");
    let data = base.join("disposable-data");
    fs::create_dir(&source)?;
    fs::write(source.join("retained.txt"), "read-only fixture source")?;
    let selection = IndexSetupSelection {
        key: policy_key(&f, 213).await?,
        expected_catalog_revision: policy_revision(&f)?,
        name: "Disposable registry index".into(),
        primary_root: source.to_str().context("fixture source")?.into(),
        data_root: data.to_str().context("fixture data")?.into(),
        collection: "disposable-registry".into(),
        additional_roots: vec![],
        setup_watch: false,
    };
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogIndexSetupDraft {
            selection: selection.clone(),
        },
    )
    .await?;
    let ControlResponse::CatalogIndexSetupDraft { draft, .. } = response else {
        anyhow::bail!(
            "disposable setup review refused: {}",
            serde_json::to_string(&response)?
        );
    };
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogIndexSetupApply { draft },
    )
    .await?;
    let ControlResponse::CatalogIndexSetupApplied { receipt } = response else {
        anyhow::bail!(
            "disposable setup refused: {}",
            serde_json::to_string(&response)?
        );
    };
    receipt.validate()?;
    assert_eq!(receipt.stage, airk_core::catalog_setup::SetupStage::Ready);

    // Use the established disposable index to exercise the native retirement
    // of a published project. The new setup above supplies the receipt churn.
    let binding = f.registrations[2].binding;
    let retired = policy_draft(&f, 214, SourceMutationSelection::RetireIndex).await?;
    let mut retirement_changes =
        crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    let lock = Connection::open(f.control.join("service-1.4.sqlite3"))?;
    let mode: String = lock.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(mode, "wal");
    lock.execute_batch("BEGIN")?;
    let before: i64 = lock.query_row(
        "SELECT revision FROM index_catalog_meta WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    // The disposable retirement must finish its registry commit while a
    // different reader pins the already published sibling's catalog snapshot.
    let applied = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogApply {
            request: retired.request.clone(),
            preview_digest: retired.preview_digest,
        },
    )
    .await?;
    let pinned: i64 = lock.query_row(
        "SELECT revision FROM index_catalog_meta WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(pinned, before);
    lock.execute_batch("ROLLBACK")?;
    drop(lock);

    if !matches!(applied, ControlResponse::CatalogApplied { .. }) {
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            let observed = crate::common::registry::request_until(
                &f.control,
                None,
                ControlMethod::CatalogReceipt {
                    caller: retired.request.caller,
                    key: retired.request.key.clone(),
                },
                deadline.into(),
            )
            .await?;
            match observed {
                ControlResponse::CatalogReceipt {
                    fence: Some(airk_core::catalog_fences::FenceObservation::Applied(receipt)),
                    ..
                } => {
                    assert_eq!(receipt.request, retired.request);
                    break;
                }
                ControlResponse::CatalogReceipt {
                    fence: Some(airk_core::catalog_fences::FenceObservation::Pending(_)),
                    ..
                }
                | ControlResponse::Retry(_) => retirement_changes.changed(deadline).await?,
                unexpected => anyhow::bail!(
                    "fixture retirement did not settle: {} / {}",
                    serde_json::to_string(&applied)?,
                    serde_json::to_string(&unexpected)?
                ),
            }
        }
    }
    assert_eq!(published_sibling_search(&f).await?, healthy_before);
    request_deletion_shutdown(&f).await?;
    stop(service).await??;

    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    let service = f.start().await?;
    let review_source = base.join("review-only-source");
    fs::create_dir(&review_source)?;
    let retirement_pending =
        !ServiceRegistry::open_saved(&f.control)?.project_was_removed(binding)?;
    let mut review = selection;
    review.primary_root = review_source.to_str().context("review source")?.into();
    review.expected_catalog_revision = policy_revision(&f)?;
    review.key = policy_key(&f, 215).await?;
    review.name = "Review after registry restart".into();
    review.data_root = base
        .join("review-only-data")
        .to_str()
        .context("review storage")?
        .into();
    review.collection = "review-only".into();
    let (list, draft) = tokio::join!(
        airkctl_full(
            &f,
            &[
                "--output=json",
                "library",
                "list",
                "--kind",
                "projects",
                "--all"
            ]
        ),
        crate::common::registry::request(
            &f.control,
            ControlMethod::CatalogIndexSetupDraft { selection: review }
        ),
    );
    let (exit, stdout, stderr) = list?;
    let draft = draft?;
    let draft_json = serde_json::to_value(&draft)?;
    eprintln!(
        "registry restart revision={} retirement_pending={retirement_pending} list_exit={exit} list={stdout} {stderr} draft={draft_json}",
        policy_revision(&f)?.get()
    );
    if exit != 0 {
        assert_eq!(exit, 1, "unexpected project list exit: {stderr}");
        assert!(
            stderr.lines().any(|line| {
                serde_json::from_str::<serde_json::Value>(line).is_ok_and(|refusal| {
                    refusal["code"] == "registry_busy"
                        && refusal["class"] == "refused"
                        && refusal["retry_after_ms"] == 100
                })
            }),
            "project list lost typed retry guidance: {stderr}"
        );
    }
    assert!(
        matches!(draft, ControlResponse::CatalogIndexSetupDraft { .. })
            || draft_json
                == serde_json::json!({"status":"retry","code":"registry_busy","retry_after_ms":100}),
        "unexpected draft refusal: {draft_json}"
    );
    assert!(!base.join("review-only-data").exists());

    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        match ServiceRegistry::open_saved(&f.control)
            .and_then(|registry| registry.project_was_removed(binding))
        {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) if airk_store::service::registry::is_read_contention(&error) => {}
            Err(error) => return Err(error),
        }
        changes.changed(deadline).await?;
    }
    assert_eq!(
        fs::read_to_string(source.join("retained.txt"))?,
        "read-only fixture source"
    );
    let (exit, stdout, stderr) = airkctl_full(
        &f,
        &[
            "--output=json",
            "library",
            "list",
            "--kind",
            "projects",
            "--all",
        ],
    )
    .await?;
    assert_eq!(exit, 0, "settled project list refused: {stdout} {stderr}");
    assert!(stdout.contains("Registry fixture 249"));
    let project = f.projects[0].to_string();
    let records_args = ["--output=json", "records", "list", "--set", &project];
    let (healthy_after, records) = tokio::join!(
        published_sibling_search(&f),
        airkctl_full(&f, &records_args)
    );
    assert_eq!(healthy_after?, healthy_before);
    let (exit, stdout, stderr) = records?;
    assert_eq!(exit, 0, "sibling Records read refused: {stdout} {stderr}");
    f.assert_sources_unchanged()?;
    request_deletion_shutdown(&f).await?;
    stop(service).await?
}

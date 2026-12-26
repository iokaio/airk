// SPDX-License-Identifier: Apache-2.0
//! Existing leaf deletion already passed on source 224ee433. These cases extend
//! the native fixture to removed ancestors and missing storage; they do not
//! assert that production currently poisons unrelated indexes.
use super::*;
use airk_core::identity::RevisionToken;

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
    json!({"query":"boundaryneedle","limit":12,"max_bytes":16384})
}

#[tokio::test]
async fn explicit_retirement_allows_fresh_subset_index() -> Result<()> {
    use airk_core::{
        catalog_management::{
            CatalogEntity, CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES,
        },
        catalog_setup::{IndexSetupSelection, SetupStage},
    };
    let mut f = Fixture::new(true)?;
    let mut service = Some(f.start().await?);
    let old = f.registrations[2].clone();
    f.session = deletion_read_grant(&f, 2, 2, 230).await?;
    let mut old_mcp = McpSession::start(&f)?;
    let original = old_mcp.call_mcp(11, "search", deletion_query())?;
    ensure!(
        original["result"]["isError"] != true,
        "original index unavailable: {original}"
    );
    f.session = deletion_read_grant(&f, 0, 1, 231).await?;
    let mut healthy = McpSession::start(&f)?;
    let baseline = healthy_deletion_read(&f, &mut healthy, 2).await?;

    let retirement = policy_draft(&f, 232, SourceMutationSelection::RetireIndex).await?;
    // The source coordinator appends a completion event after durable cleanup.
    #[cfg(target_os = "linux")]
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(
        &f.control.join(airk_core::service_logs::LOG_DIRECTORY),
    )?;
    #[cfg(not(target_os = "linux"))]
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    apply_policy(&f, &retirement).await?;
    purge_retained_index(&f, 234).await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    let retired = CatalogEntity::Index { id: f.indexes[2] };
    loop {
        let removed = || {
            let registry = ServiceRegistry::open_saved_before(&f.control, Some(deadline))?;
            let removed = registry.project_was_removed(old.binding)?;
            #[cfg(not(target_os = "linux"))]
            let removed = {
                let mut registry = registry;
                removed && registry.catalog_detail(&retired, None)?.item.is_none()
            };
            Ok(removed)
        };
        match removed() {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) if airk_store::service::registry::is_read_contention(&error) => {}
            Err(error) => return Err(error),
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
    #[cfg(target_os = "linux")]
    let fresh_key = {
        // Obtaining the existing setup key runs the metadata owner's pruning
        // turn after the exact removal is recorded.
        let key = tokio::time::timeout_at(deadline.into(), policy_key(&f, 233)).await??;
        let mut registry = ServiceRegistry::open_saved_before(&f.control, Some(deadline))?;
        ensure!(
            registry.catalog_detail(&retired, None)?.item.is_none(),
            "the acknowledged retirement still has a catalog definition"
        );
        key
    };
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
    #[cfg(not(target_os = "linux"))]
    let fresh_key = policy_key(&f, 233).await?;
    let selection = IndexSetupSelection {
        key: fresh_key,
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
        exclusions: vec![],
        generated_files: None,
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

/// A group in review refuses every owner evidence operation under that base.
async fn group_read_refuses(f: &Fixture, group: usize) -> Result<()> {
    let group = f.projects[group].to_string();
    for operation in [
        json!({"op":"search","input":{"query":"boundaryneedle","limit":12}}),
        json!({"op":"read","input":{"path":"api/policy.md"}}),
        json!({"op":"overview","input":{"brief":true}}),
    ] {
        let refused = common::native::owner_evidence(&f.control, &group, operation, None, None)
            .await?
            .err()
            .context("a group in review answered an owner read")?;
        assert_eq!(refused.code, "group_review_required", "{refused:?}");
        assert!(!refused.retryable);
    }
    Ok(())
}

/// A group with a place that is gone waits for its owner. It keeps the rules of
/// that folder, and a read of the group names each of them and why.
async fn group_needs_review(f: &Fixture, group: usize, gone: usize, why: &str) -> Result<()> {
    let id = f.projects[group].to_string();
    let shown = common::ctl::data(&public(f, &["group", "show", &id, "--json"]).await?)?;
    let rules: Vec<_> = shown["members"]
        .as_array()
        .context("the group shows no members")?
        .iter()
        .filter(|member| member["index_id"] == json!(f.indexes[gone]))
        .flat_map(|member| member["rules"].as_array().into_iter().flatten())
        .map(|rule| {
            let reason = if why == PLACE_GONE {
                "root_replaced"
            } else {
                "folder_removed"
            };
            assert_eq!(
                rule["review"], reason,
                "group show did not mark the live refusal"
            );
            rule["id"].as_str().context("group rule ID")
        })
        .collect::<Result<_>>()?;
    ensure!(
        !rules.is_empty(),
        "the group lost the rules of the folder that is gone: {shown}"
    );
    let found = public(f, &["search", "boundaryneedle", "--in", &id, "--json"]).await?;
    let (exit, error, _) = common::ctl::error(&found)?;
    assert_eq!(exit, 1, "{error}");
    let reasons: Vec<_> = rules.iter().map(|rule| format!("{rule} ({why})")).collect();
    assert_eq!(
        error,
        json!({"code": "group_review_required", "retryable": false,
            "message": format!("Review the group before using it. To review: {}.", reasons.join(", ")),
            "hint": "airk group show <group>"})
    );
    Ok(())
}

const PLACE_GONE: &str = "the folder was deleted, moved or replaced, or cannot be reached";

async fn healthy_deletion_read(f: &Fixture, mcp: &mut McpSession, id: u64) -> Result<Value> {
    healthy_deletion_read_checked(f, mcp, id, false).await
}

/// The fixture purges folder 2 while these reads select only folder 1.
async fn healthy_deletion_read_checked(
    f: &Fixture,
    mcp: &mut McpSession,
    id: u64,
    pruning: bool,
) -> Result<Value> {
    let expected = f
        .session
        .index_ids
        .as_ref()
        .filter(|ids| ids.len() == 1)
        .context("healthy read must select exactly one index")?[0];
    let folder = expected.to_string();
    wait_at_rest(f, 1, "unwatched").await?;
    let owner = common::native::owner_evidence(
        &f.control,
        &folder,
        json!({"op":"search","input":{"query":"boundaryneedle","limit":12}}),
        None,
        None,
    )
    .await?
    .map_err(|error| anyhow::anyhow!("{error:?}"))?;
    let args = deletion_query();
    let (wire, piped) = if pruning {
        deletion_reads_across_prune(f, mcp, id, &args).await?
    } else {
        mcp.transport.fresh_tcp()?;
        let wire = mcp.call_mcp(id, "search", args.clone())?;
        (wire, mcp.pipe(f, "search", &args).await?)
    };
    if wire["result"]["isError"] == true || piped["isError"] == true {
        anyhow::bail!(
            "healthy index refused: MCP={wire}; pipe={piped}; {}",
            deletion_read_diagnostics(f)
        );
    }
    let agent = agent_parity_body(&piped)?;
    assert_eq!(agent, agent_parity_body(&wire["result"])?);
    let publication = owner.context.publications.as_slice();
    ensure!(
        publication.len() == 1 && publication[0].index_id == expected,
        "healthy owner read changed its index scope: {publication:?}"
    );
    let airk_core::evidence_read::EvidenceResult::Search(search) = owner.result else {
        anyhow::bail!("owner search returned another operation");
    };
    assert!(
        !search.results.is_empty(),
        "the owner lost healthy evidence"
    );
    assert_eq!(
        agent["result"]["output"]["results"],
        serde_json::to_value(&search.results)?
    );
    assert_eq!(agent["status"]["members"][0]["index_id"], json!(expected));
    assert_eq!(
        agent["status"]["members"][0]["revision"],
        json!(publication[0].revision)
    );
    let revision = publication[0].revision.context("healthy publication")?;
    if pruning {
        assert_healthy_deletion_results(f, &agent, revision)?;
    }
    serde_json::to_value(revision).map_err(Into::into)
}

/// Observe the specific retirement using one read-only registry snapshot.
/// A cleanup receipt may appear before the definition and its disabled source
/// are pruned, so the receipt alone does not identify the availability cut.
#[derive(Debug)]
struct PruneObservation {
    availability: i64,
    tombstone: bool,
    disabled_sources: i64,
    removal_recorded: bool,
}

impl PruneObservation {
    fn read(f: &Fixture) -> Result<Self> {
        let registry = Connection::open_with_flags(
            f.control.join("service-1.4.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let index = f.indexes[2].to_string();
        let project = f.registrations[2].binding.to_string();
        Ok(registry.query_row(
            "SELECT revision,
                    EXISTS(SELECT 1 FROM index_definitions WHERE id=?1 AND tombstone=1),
                    (SELECT count(*) FROM index_sources WHERE index_id=?1 AND enabled=0),
                    EXISTS(SELECT 1 FROM service_removed_projects WHERE binding=?2)
             FROM agent_availability_fence WHERE id=1",
            rusqlite::params![index, project],
            |row| {
                Ok(Self {
                    availability: row.get(0)?,
                    tombstone: row.get(1)?,
                    disabled_sources: row.get(2)?,
                    removal_recorded: row.get(3)?,
                })
            },
        )?)
    }

    /// The Store registry contract advances the service-wide availability
    /// fence when the disabled source row of the retired definition is removed.
    fn check_reply(&self, after: &Self, reply: &Value) -> Result<bool> {
        if reply["isError"] != true {
            assert_eq!(reply["isError"], false, "{reply}");
            return Ok(false);
        }
        assert!(
            self.tombstone
                && self.disabled_sources == 1
                && !after.tombstone
                && after.disabled_sources == 0
                && after.removal_recorded
                && self.availability.checked_add(1) == Some(after.availability),
            "healthy read refused without the exact retired-source prune: {self:?} -> {after:?}; {reply}"
        );
        let [item] = reply["content"]
            .as_array()
            .context("refusal content")?
            .as_slice()
        else {
            anyhow::bail!("the refusal returned extra content: {reply}");
        };
        assert_eq!(item["type"], "text");
        assert_eq!(
            agent_parity_body(reply)?,
            json!({"error":{
                "code":"scoped_read_unavailable",
                "message":"Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin.",
                "retryable":false
            }})
        );
        Ok(true)
    }
}

async fn deletion_reads_across_prune(
    f: &Fixture,
    mcp: &mut McpSession,
    id: u64,
    args: &Value,
) -> Result<(Value, Value)> {
    mcp.transport.fresh_tcp()?;
    let before_mcp = PruneObservation::read(f)?;
    let params = json!({"name":"search","arguments":args});
    let wire = mcp.request(id, "tools/call", params.clone())?;
    let before_pipe = PruneObservation::read(f)?;
    let mcp_crossed = before_mcp.check_reply(&before_pipe, &wire["result"])?;
    let piped = mcp.pipe(f, "search", args).await?;
    let pipe_crossed = before_pipe.check_reply(&PruneObservation::read(f)?, &piped)?;
    if !mcp_crossed && !pipe_crossed {
        return Ok((wire, piped));
    }

    // The crossed reply was checked as a refusal. Compare two new admissions
    // after the prune, each of which must return the complete healthy result.
    eprintln!(
        "retired-source pruning fenced a healthy read (MCP={mcp_crossed}, pipe={pipe_crossed})"
    );
    mcp.transport.fresh_tcp()?;
    let wire = mcp.request(id + 1_000, "tools/call", params)?;
    let piped = mcp.pipe(f, "search", args).await?;
    Ok((wire, piped))
}

fn assert_healthy_deletion_results(
    f: &Fixture,
    agent: &Value,
    revision: RevisionToken,
) -> Result<()> {
    use sha2::{Digest, Sha256};

    let output = &agent["result"]["output"];
    assert_eq!(agent["result"]["op"], "search");
    assert_eq!(agent["status"]["coverage"], "complete");
    assert_eq!(agent["status"]["members"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        agent["status"]["selection"],
        json!({"include":[{"at":place(f, 1, ""),"mode":"subtree"}]})
    );
    assert_eq!(output["total"], json!({"kind":"exact","count":4}));
    let rows = output["results"].as_array().context("healthy results")?;
    assert_eq!(rows.len(), 4);
    let verification = output["verification"]
        .as_array()
        .context("healthy verification")?;
    assert_eq!(verification.len(), 4);
    for directory in ["api", "api-other", "impl", "private"] {
        let path = format!("{directory}/policy.md");
        let text = format!("# boundaryneedle 1 {directory}");
        let source = format!("{text}\nOriginal isolated source.\n");
        let digest = Sha256Digest::from_bytes(Sha256::digest(source).into());
        let at = place(f, 1, &path);
        let row = rows
            .iter()
            .find(|row| row["at"] == at)
            .context("healthy hit")?;
        assert_eq!(row["path"], path);
        assert_eq!(row["text"], text);
        assert_eq!(row["revision"], json!(revision));
        assert_eq!(row["content_hash"], json!(digest));
        assert_eq!(
            row["citation"],
            json!({"at":at,"revision":revision,"content_hash":digest,
                "location":{"Lines":{"start":1,"end":1}}})
        );
        assert_eq!(row["category"], "documents");
        assert_eq!(row["hit"], "reference");
        let reference = airk_core::evidence_reference::EvidenceReference::parse(
            row["ref"].as_str().context("healthy reference")?,
        )?;
        assert_eq!(serde_json::to_value(reference.at)?, at);
        assert_eq!(reference.content_hash, digest);
        assert_eq!(
            reference.location,
            airk_core::DocumentLocation::Lines { start: 1, end: 1 }
        );
        assert_eq!(reference.cells, None);
        assert!(verification.contains(&json!({"at":at,"check":"matched"})));
    }
    Ok(())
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

// Without its storage the folder answers no read. The group that holds it is
// refused as a whole with the reason. The folder itself, named directly over
// both transports, is a tool result that says so and no RPC failure. As a
// member beside a healthy folder it is in `union_loss_observations`.
async fn missing_storage_reads(f: &Fixture, mcp: &mut McpSession, first_id: u64) -> Result<()> {
    group_needs_review(f, 2, 2, PLACE_GONE).await?;
    group_read_refuses(f, 2).await?;
    for id in first_id..first_id + 2 {
        let arguments = json!({"path":"api/policy.md"});
        let wire = mcp.call_mcp(id, "read_source", arguments.clone())?;
        ensure!(
            wire.get("error").is_none() && wire["result"].is_object(),
            "missing storage produced an RPC failure instead of a tool result: {wire}"
        );
        let piped = mcp.pipe(f, "read_source", &arguments).await?;
        assert_eq!(wire["result"]["isError"], true, "{wire}");
        assert_eq!(piped["isError"], true, "{piped}");
        policy_parity("missing storage agent pipe/MCP", &piped, &wire["result"])?;
        assert_eq!(
            body(&piped)?,
            json!({"error":{
                "code":"scoped_read_unavailable","retryable":false,
                "message":"Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin."
            }}),
            "{piped}"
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
    let mut f = Fixture::with_runtime_layout(true, 3, Some(data_lost))?;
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
    let warm = affected.call_mcp(10, "search", deletion_query())?;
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
    purge_retained_index(&f, 145).await?;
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
            healthy_deletion_read_checked(&f, &mut healthy, 70, true).await? == baseline,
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
        // The cleanup receipt can precede pruning of the disabled source.
        healthy_deletion_read_checked(&f, &mut healthy, 80, true).await? == baseline,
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
    wait_at_rest(&f, 2, "unwatched").await?;
    let folder = f.indexes[2].to_string();
    let owner = common::native::owner_evidence(
        &f.control,
        &folder,
        json!({"op":"search","input":{"query":"boundaryneedle","limit":12}}),
        None,
        None,
    )
    .await?
    .map_err(|error| anyhow::anyhow!("{error:?}"))?;
    let airk_core::evidence_read::EvidenceResult::Search(search) = owner.result else {
        anyhow::bail!("owner search returned another operation");
    };
    let args = deletion_query();
    let wire = affected.call_mcp(102, "search", args.clone())?;
    let piped = affected.pipe(&f, "search", &args).await?;
    let actual = agent_parity_body(&wire["result"])?;
    assert_eq!(actual, agent_parity_body(&piped)?);
    let rows = serde_json::to_value(&search.results)?;
    assert_eq!(rows, actual["result"]["output"]["results"]);
    let mut paths = search
        .results
        .iter()
        .map(|row| row.path.as_str())
        .collect::<Vec<_>>();
    paths.sort_unstable();
    assert_eq!(
        paths,
        ["api-other/policy.md", "impl/policy.md", "private/policy.md"]
    );
    let absent = affected.call_mcp(111, "read_source", json!({"path":"api/policy.md"}))?;
    assert_eq!(
        http::agent_error(&absent)?["code"],
        "scoped_read_unavailable"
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
    purge_retained_index(&f, 154).await?;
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
            healthy_deletion_read_checked(&f, &mut healthy, 105, true).await? == before,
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
    purge_retained_index(&f, 163).await?;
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
            healthy_deletion_read_checked(&f, &mut healthy, 112, true).await? == before,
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
struct RetainedOrdinaryCredit {
    registration: airk_core::service::ProjectRegistration,
    scope: airk_store::quota::CurrentGrantScope,
    path: PathBuf,
    bytes: Vec<u8>,
}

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
    use airk_core::{
        catalog_management::{CatalogEntity, CatalogItem},
        group_rules::{GroupRuleDraft, RuleMode},
        index_catalog::SourceRootId,
        location_selection::Location,
    };
    // Project2 already owns A whole. Add the api-only scope that Project0 has
    // in B; Project0/index0 never becomes part of this default reviewed union.
    let mut registry = ServiceRegistry::open_saved(&f.control)?;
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
    let rule = |index: usize, source: u8, path: &str| GroupRuleDraft {
        at: Location {
            index_id: f.indexes[index],
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([source; 16])),
            path: path.into(),
        },
        mode: RuleMode::Subtree,
    };
    union_apply(
        f,
        220,
        CatalogOperation::SetGroupRules {
            id: project.id,
            expected_scope_revision: project.scope_revision,
            rules: vec![rule(2, 52, ""), rule(1, 51, "api")],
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

fn union_operation() -> Value {
    json!({"op":"search","input":{"query":"boundaryneedle","limit":12}})
}

async fn union_read(f: &Fixture) -> Result<airk_core::evidence_read::EvidenceReadReply> {
    common::native::owner_evidence(
        &f.control,
        &f.projects[2].to_string(),
        union_operation(),
        None,
        None,
    )
    .await?
    .map_err(|error| anyhow::anyhow!("reviewed group refused: {error:?}"))
}

fn union_healthy_identity(
    reply: &airk_core::evidence_read::EvidenceReadReply,
    index: IndexId,
) -> Result<Value> {
    use airk_core::evidence_read::EvidenceResult;
    let publication = reply
        .context
        .publications
        .iter()
        .find(|member| member.index_id == index)
        .context("healthy publication omitted")?;
    let EvidenceResult::Search(found) = &reply.result else {
        anyhow::bail!("union reply omitted search results");
    };
    let rows: Vec<_> = found
        .results
        .iter()
        .filter(|row| row.at.index_id == index)
        .collect();
    ensure!(
        !rows.is_empty(),
        "selected folder yielded no evidence: {reply:?}"
    );
    Ok(json!({"publication":publication, "rows":rows}))
}
/// The healthy folder of the union as an agent and its owner read it by name.
async fn union_healthy_folder(f: &Fixture) -> Result<(Value, Value)> {
    let id = f.indexes[1].to_string();
    let open = owner_read(f, open_selection(&[&id], &[]), "search", &deletion_query()).await?;
    ensure!(
        open["status"]["members"][0]["revision"].is_string()
            && open["result"]["output"]["results"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty()),
        "the healthy folder returned no evidence: {open}"
    );
    let shown = public(f, &["search", "boundaryneedle", "--in", &id, "--json"]).await?;
    let mut shown = common::ctl::data(&shown)?;
    ensure!(
        shown["coverage"] == "complete"
            && shown["results"].as_array().is_some_and(|r| !r.is_empty()),
        "the owner lost the healthy folder: {shown}"
    );
    // When the folder was looked at differs, and what was found does not.
    let shown = json!({"results": shown["results"].take(), "members": shown["members"].take()});
    Ok((
        json!({"publication": open["status"]["members"][0]["revision"], "hits": open["result"]["output"]["results"]}),
        shown,
    ))
}

/// What everybody sees after the directory of one folder is gone. Its group
/// waits for the owner. The other folder answers as before. An agent is refused
/// every read that names the folder, because its place cannot be verified. Its
/// owner still reads what AIRK kept, marked as missing from disk, and once the
/// storage is gone too there is nothing to read.
async fn union_loss_observations(
    f: &Fixture,
    healthy: &(Value, Value),
    data_lost: bool,
) -> Result<()> {
    group_needs_review(f, 2, 2, PLACE_GONE).await?;
    group_read_refuses(f, 2).await?;
    assert_eq!(&union_healthy_folder(f).await?, healthy);
    let gone = f.indexes[2].to_string();
    for (tool, arguments) in [
        ("read_source", json!({"path":"api/policy.md"})),
        ("map_change", json!({"target":"api/policy.md"})),
        (
            "related_code",
            json!({"target":"api/policy.md","focus":"callers"}),
        ),
    ] {
        let response = read_envelope(f, open_selection(&[&gone], &[]), tool, &arguments).await?;
        assert_eq!(response["isError"], true, "{response}");
        assert_eq!(
            body(&response)?["error"]["code"],
            "scoped_read_unavailable",
            "{response}"
        );
    }
    let shown = String::from_utf8(public(f, &["folder", "show", &gone]).await?.stdout)?;
    let lines: Vec<_> = shown.lines().collect();
    ensure!(
        lines[0].starts_with("combined2 (")
            && lines[1].ends_with(" (not found)")
            && lines[2].ends_with(" (not found)") == data_lost,
        "the folder does not say what is gone: {shown}"
    );
    let found = public(f, &["search", "boundaryneedle", "--in", &gone, "--json"]).await?;
    if data_lost {
        let (exit, error, _) = common::ctl::error(&found)?;
        assert_eq!(
            (exit, &error["code"], &error["retryable"]),
            (1, &json!("worker_start_exhausted"), &json!(false)),
            "{error}"
        );
    } else {
        let found = common::ctl::data(&found)?;
        let results = found["results"].as_array().context("retained results")?;
        assert_eq!(results.len(), 4, "{found}");
        let verification = found["verification"]
            .as_array()
            .context("retained checks")?;
        assert_eq!(verification.len(), results.len(), "{found}");
        for row in results {
            assert!(
                verification.contains(&json!({"at": row["at"], "check": "missing"})),
                "a file that is gone was not marked: {row}"
            );
        }
    }
    Ok(())
}

async fn deleted_default_union_case(data_lost: bool) -> Result<()> {
    let mut f = Fixture::with_runtime_layout(true, 3, Some(data_lost))?;
    let mut service = Some(f.start().await?);
    deletion_default_union(&mut f).await?;
    let frozen_session = f.session.clone();
    let frozen_revision = policy_revision(&f)?;
    let b_source = Path::new(&f.registrations[1].root).join("api/policy.md");
    let b_bytes = fs::read(&b_source)?;
    wait_at_rest(&f, 2, "unwatched").await?;
    let before = union_read(&f).await?;
    let bindings: std::collections::BTreeSet<_> = before
        .context
        .publications
        .iter()
        .map(|member| member.index_id)
        .collect();
    assert_eq!(bindings, [f.indexes[1], f.indexes[2]].into_iter().collect());
    let state = serde_json::to_value(&before)?;
    assert_eq!(
        state["status"]["selection"],
        json!({"include":[
            {"at":place(&f, 1, "api"), "mode":"subtree"},
            {"at":place(&f, 2, ""), "mode":"subtree"},
        ]}),
        "{state}"
    );
    assert_eq!(state["status"]["coverage"], "complete", "{state}");
    let expected_b = union_healthy_identity(&before, f.indexes[1])?;
    union_healthy_identity(&before, f.indexes[2])?;
    let healthy = union_healthy_folder(&f).await?;
    let warm_window = f.session_window().await?;
    if data_lost {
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
        union_loss_observations(&f, &healthy, false).await?;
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
    union_loss_observations(&f, &healthy, data_lost).await?;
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
    retire_default_union_and_review_same_project(&mut f, &expected_b, &before.context).await?;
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

async fn retire_and_check_fixed_window(
    f: &Fixture,
    project_before: &airk_core::index_catalog::QueryProject,
    old_context: &airk_core::evidence_read::ReadContext,
) -> Result<()> {
    use airk_core::catalog_management::CatalogItem;
    let retirement = policy_draft(f, 223, SourceMutationSelection::RetireIndex).await?;
    let expected_scope_revision = project_before.scope_revision.next()?;
    let expected_defaults_revision = project_before.defaults_revision.next()?;
    ensure!(
        retirement
            .preview
            .before
            .contains(&CatalogItem::Project(project_before.clone())),
        "Retire review omitted the group that holds A: {:?}",
        retirement.preview.before
    );
    // The review says what happens to the group: A leaves its defaults, and its
    // rule waits for the owner.
    ensure!(
        retirement
            .preview
            .after
            .iter()
            .any(|item| matches!(item, CatalogItem::Project(value)
            if value.id == f.projects[2]
                && value.default_indexes == vec![f.indexes[1]]
                && value.scope_revision == expected_scope_revision
                && value.defaults_revision == expected_defaults_revision
                && value.group.review.len() == 1
                && value.group.review[0].review
                    == airk_core::group_rules::RuleReviewReason::FolderRemoved)),
        "Retire review omitted the resulting group: {:?}",
        retirement.preview.after
    );
    let mut changes = crate::combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    apply_policy(f, &retirement).await?;
    purge_retained_index(f, 224).await?;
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
    // The old scope stays refused while the owner reviews the removed folder.
    let refusal = common::native::owner_evidence(
        &f.control,
        &f.projects[2].to_string(),
        union_operation(),
        Some(old_context),
        None,
    )
    .await?
    .err()
    .context("pre-retirement context read a group pending review")?;
    assert_eq!(refusal.code, "read_context_changed", "{refusal:?}");
    assert!(!refusal.retryable);
    assert_eq!(
        serde_json::to_value(refusal.details)?,
        json!({"kind":"changed","what":"scope"})
    );
    group_read_refuses(f, 2).await
}
async fn retire_default_union_and_review_same_project(
    f: &mut Fixture,
    expected_b: &Value,
    old_context: &airk_core::evidence_read::ReadContext,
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
    pipe::while_owned(
        &f.control,
        &old_window,
        retire_and_check_fixed_window(f, &project_before, old_context),
    )
    .await?;
    let mut registry = ServiceRegistry::open_saved(&f.control)?;
    let detail = registry.catalog_detail(&CatalogEntity::Project { id: f.projects[2] }, None)?;
    ensure!(
        matches!(detail.item,Some(CatalogItem::Project(value)) if value.default_indexes==vec![f.indexes[1]]),
        "A survived in current same-Project defaults after cleanup"
    );
    // The rule of the removed folder stays as evidence, and the group stays
    // closed until its owner edits it.
    let Some(CatalogItem::Membership(kept)) = registry
        .catalog_detail(
            &CatalogEntity::Membership {
                project_id: f.projects[2],
                index_id: f.indexes[2],
            },
            None,
        )?
        .item
    else {
        anyhow::bail!("the group lost the evidence of the removed folder");
    };
    ensure!(
        kept.rules.len() == 1
            && kept.rules[0].review
                == Some(airk_core::group_rules::RuleReviewReason::FolderRemoved),
        "the rule of the removed folder does not say so: {kept:?}"
    );
    let Some(CatalogItem::Membership(healthy)) = registry
        .catalog_detail(
            &CatalogEntity::Membership {
                project_id: f.projects[2],
                index_id: f.indexes[1],
            },
            None,
        )?
        .item
    else {
        anyhow::bail!("the group lost its healthy folder");
    };
    drop(registry);
    group_needs_review(f, 2, 2, "the folder was removed from AIRK").await?;
    union_apply(
        f,
        226,
        airk_core::catalog_management::CatalogOperation::SetGroupRules {
            id: f.projects[2],
            expected_scope_revision: kept.revision,
            rules: healthy
                .rules
                .into_iter()
                .map(|rule| airk_core::group_rules::GroupRuleDraft {
                    at: rule.at,
                    mode: rule.mode,
                })
                .collect(),
        },
    )
    .await?;
    // A NEW window over the SAME default Project selector (fresh W4 at the
    // current revision). No index_ids=B convenience subset is named.
    let current = f.member_indexes(&old_session.project_ids).await?;
    ensure!(
        current == vec![f.indexes[1]],
        "the reviewed group retained A or lost B: {current:?}"
    );
    ensure!(
        f.session.project_ids == old_session.project_ids && f.session.index_ids.is_none(),
        "cleanup test narrowed the default Project selection"
    );
    let expired = common::native::owner_evidence(
        &f.control,
        &f.projects[2].to_string(),
        union_operation(),
        Some(old_context),
        None,
    )
    .await?
    .err()
    .context("pre-retirement context silently narrowed to B")?;
    assert_eq!(expired.code, "read_context_changed", "{expired:?}");
    assert!(!expired.retryable);
    assert_eq!(
        serde_json::to_value(expired.details)?,
        json!({"kind":"changed","what":"scope"})
    );
    let native = union_read(f).await?;
    assert_eq!(
        native
            .context
            .publications
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>(),
        [f.indexes[1]]
    );
    assert_eq!(&union_healthy_identity(&native, f.indexes[1])?, expected_b);

    let mut fresh = McpSession::start_scope(f, http::Scope::sets([f.projects[2]]))?;
    let arguments = deletion_query();
    let wire = fresh.call_mcp(241, "search", arguments.clone())?;
    let piped = fresh.pipe(f, "search", &arguments).await?;
    let read = agent_parity_body(&wire["result"])?;
    assert_eq!(agent_parity_body(&piped)?, read);
    assert_eq!(
        read["status"]["members"],
        serde_json::to_value(&native.status)?["members"]
    );
    assert_eq!(read["result"]["output"]["results"], expected_b["rows"]);
    ensure!(
        fs::read(b_path)? == b_source,
        "A retirement/cleanup changed healthy B source bytes"
    );
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
async fn published_sibling_search(f: &Fixture) -> Result<Value> {
    let index = f.indexes[1].to_string();
    let reply = common::native::owner_evidence(&f.control, &index, union_operation(), None, None)
        .await?
        .map_err(|error| anyhow::anyhow!("sibling evidence failed: {error:?}"))?;
    union_healthy_identity(&reply, f.indexes[1])
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[tokio::test]
async fn registry_projects_and_setup_draft_during_retirement_restart() -> Result<()> {
    use airk_core::catalog_management::{CatalogOperation, CatalogRequest};
    use airk_core::catalog_setup::IndexSetupSelection;
    use airk_core::service::RequestKey;

    let f = Fixture::with_agent_code(true, false)?;
    let project = f.projects[0];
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
            operation: CatalogOperation::RenameProject {
                id: project,
                expected_definition_revision: definition_revision,
                name: format!("Registry fixture {n}"),
            },
        };
        let review = registry.catalog_preview(&request)?;
        revision = registry
            .catalog_apply(&request, review.identity()?)?
            .catalog_revision;
        definition_revision = definition_revision.next()?;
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
        exclusions: vec![],
        generated_files: None,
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
    // The restart has to finish the deletion that this purge begins.
    purge_retained_index(&f, 216).await?;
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
        public(&f, &["group", "list", "--json"]),
        crate::common::registry::request(
            &f.control,
            ControlMethod::CatalogIndexSetupDraft { selection: review }
        ),
    );
    let list = list?;
    let draft = draft?;
    let draft_json = serde_json::to_value(&draft)?;
    eprintln!(
        "registry restart revision={} retirement_pending={retirement_pending} list={list:?} draft={draft_json}",
        policy_revision(&f)?.get()
    );
    if !list.status.success() {
        let (exit, error, _) = common::ctl::error(&list)?;
        assert_eq!(exit, 1, "unexpected group list exit: {error}");
        assert!(
            error["code"] == "registry_busy"
                && error["retryable"] == true
                && error["retry_after_ms"] == 100,
            "group list lost typed retry guidance: {error}"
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
    let groups = common::ctl::data(&public(&f, &["group", "list", "--json"]).await?)?;
    assert!(
        groups["groups"]
            .as_array()
            .context("settled groups")?
            .iter()
            .any(|row| row["group"]["name"] == "Registry fixture 249"),
        "{groups}"
    );
    assert_eq!(published_sibling_search(&f).await?, healthy_before);
    f.assert_sources_unchanged()?;
    request_deletion_shutdown(&f).await?;
    stop(service).await?
}

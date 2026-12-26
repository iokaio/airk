// SPDX-License-Identifier: Apache-2.0
use super::super::super::{IndexPurgeRefused, operations::index_record, setup::IndexSetupConflict};
use super::*;
use airk_core::catalog_management::CatalogItem;

fn retire_request(
    registry: &mut ServiceRegistry,
    original: &CatalogRequest,
) -> Result<CatalogRequest> {
    let CatalogOperation::BeginIndexSourceChange { id, .. } = &original.operation else {
        unreachable!()
    };
    let (_, definition, source, _, _) = registration(&registry.connection, *id)?;
    let (namespace, epoch) = registry.request_epoch()?;
    let mut request = original.clone();
    request.caller = Incarnation::from_bytes([105; 16]);
    request.key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([106; 16]),
    };
    request.expected_catalog_revision = super::super::super::state(&registry.connection)?.revision;
    request.operation = CatalogOperation::RetireIndex {
        id: *id,
        expected_definition_revision: definition,
        expected_source_revision: source,
        reason: IndexRetirementReason::Explicit,
    };
    Ok(request)
}

fn id(request: &CatalogRequest) -> IndexId {
    match &request.operation {
        CatalogOperation::RetireIndex { id, .. } => *id,
        _ => unreachable!(),
    }
}

#[test]
fn retired_index_name_is_available_before_backing_cleanup() -> Result<()> {
    use airk_core::catalog_setup::{IndexSetupRequest, SetupSource};

    let (temp, mut registry, original) = fixture()?;
    let retirement = retire_request(&mut registry, &original)?;
    let retired_id = id(&retirement);
    apply(&mut registry, &retirement)?;
    let retired = registry
        .catalog_index_retirement_evidence(retired_id)?
        .context("retired definition missing before cleanup")?;
    assert!(retired.index.tombstone);
    assert_eq!(retired.index.name, "Source fixture");
    assert_eq!(retired.index.index_data, Some(RemovedIndexData::Retained));
    assert!(registry.pending_project_removals(None, 1)?.is_empty());

    let base = temp.path().canonicalize()?;
    let (namespace, epoch) = registry.request_epoch()?;
    let registration = ProjectRegistration::new(
        base.join("extra").to_str().unwrap().into(),
        base.join("replacement-data").to_str().unwrap().into(),
        "replacement".into(),
    )?;
    let setup = IndexSetupRequest {
        caller: retirement.caller,
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([107; 16]),
        },
        expected_catalog_revision: registry
            .catalog_state()?
            .context("catalog missing")?
            .revision,
        name: "SOURCE FIXTURE".into(),
        sources: vec![SetupSource {
            canonical_path: registration.root.clone(),
            owner: true,
            aliases: Vec::new(),
        }],
        registration,
        setup_watch: false,
        exclusions: vec![],
        moves: None,
        generated_files: None,
    };
    registry.preflight_index_setup_name(&setup)?;
    let reservation = registry.reserve_index_setup(&setup)?;
    assert_ne!(reservation.index_id, retired_id);
    assert_eq!(reservation.request.name, "SOURCE FIXTURE");
    assert!(
        registry
            .catalog_index_retirement_evidence(retired_id)?
            .is_some()
    );
    Ok(())
}

#[test]
fn full_native_retirement_evidence_preserves_pending_source_state_and_current_clock() -> Result<()>
{
    let (_temp, mut registry, original) = fixture()?;
    apply(&mut registry, &original)?;
    let request = retire_request(&mut registry, &original)?;
    assert!(
        registry
            .catalog_index_retirement_evidence(id(&request))?
            .is_none()
    );
    let retired = apply(&mut registry, &request)?;
    // Native retirement invalidates unknown legacy keys by advancing the global
    // request epoch. A new independent mutation must obtain a fresh native key.
    let (namespace, epoch) = registry.request_epoch()?;
    assert!(epoch > request.key.epoch);
    let mut unrelated = request.clone();
    unrelated.key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([107; 16]),
    };
    unrelated.expected_catalog_revision = retired.metadata.catalog_revision;
    let group =
        airk_core::index_catalog::QueryProjectId::from_identity(Incarnation::from_bytes([108; 16]));
    registry.connection.execute(
        "INSERT INTO query_projects VALUES(?1,'Reviewed',1,1,1)",
        [group.to_string()],
    )?;
    unrelated.operation = CatalogOperation::RenameProject {
        id: group,
        expected_definition_revision: CatalogRevision::INITIAL,
        name: "Current native clock".into(),
    };
    let preview = registry.catalog_preview(&unrelated)?.identity()?;
    let current = registry.catalog_apply(&unrelated, preview)?;
    let evidence = registry
        .catalog_index_retirement_evidence(id(&request))?
        .context("native proof missing")?;
    evidence.validate()?;
    assert_eq!(evidence.retirement, retired);
    assert_eq!(evidence.catalog_clock.revision, current.catalog_revision);
    assert_eq!(
        evidence.index.source_import,
        airk_core::index_catalog::SourceImportState::PendingMetadata
    );
    assert_ne!(
        evidence.retirement.request.caller, original.caller,
        "actual native caller need not be the source operation's UI caller"
    );
    assert!(
        registry
            .catalog_index_retirement_evidence(IndexId::from_identity(Incarnation::from_bytes(
                [109; 16]
            )))?
            .is_none()
    );
    Ok(())
}

#[test]
fn tombstone_alone_is_not_retirement_evidence_and_corrupt_or_stale_proof_refuses() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let request = retire_request(&mut registry, &original)?;
    registry.connection.execute(
        "UPDATE index_definitions SET tombstone=1 WHERE id=?1",
        [id(&request).to_string()],
    )?;
    assert!(
        registry
            .catalog_index_retirement_evidence(id(&request))?
            .is_none()
    );
    registry.connection.execute(
        "UPDATE index_definitions SET tombstone=0 WHERE id=?1",
        [id(&request).to_string()],
    )?;
    let retired = apply(&mut registry, &request)?;
    registry.connection.execute(
        "UPDATE index_operation_receipts SET payload=X'7b7d' WHERE id=?1",
        [retired.metadata.operation_id.to_string()],
    )?;
    assert!(
        registry
            .catalog_index_retirement_evidence(id(&request))
            .is_err()
    );
    registry.connection.execute(
        "UPDATE index_operation_receipts SET payload=?1 WHERE id=?2",
        params![
            serde_json::to_vec(&retired)?,
            retired.metadata.operation_id.to_string()
        ],
    )?;
    registry.connection.execute(
        "UPDATE index_definitions SET source_revision=source_revision+1 WHERE id=?1",
        [id(&request).to_string()],
    )?;
    assert!(
        registry
            .catalog_index_retirement_evidence(id(&request))
            .is_err()
    );
    registry.connection.execute(
        "UPDATE index_definitions SET source_revision=source_revision-1 WHERE id=?1",
        [id(&request).to_string()],
    )?;
    registry.connection.execute(
        "UPDATE index_sources SET enabled=1 WHERE index_id=?1",
        [id(&request).to_string()],
    )?;
    assert!(
        registry
            .catalog_index_retirement_evidence(id(&request))
            .is_err()
    );
    registry.connection.execute(
        "UPDATE index_sources SET enabled=0 WHERE index_id=?1",
        [id(&request).to_string()],
    )?;
    registry.connection.execute(
        "UPDATE index_definitions SET active_registration=NULL WHERE id=?1",
        [id(&request).to_string()],
    )?;
    assert!(
        registry
            .catalog_index_retirement_evidence(id(&request))
            .is_err()
    );
    Ok(())
}

#[test]
fn native_retirement_evidence_rejects_ambiguous_full_saved_lineage() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let request = retire_request(&mut registry, &original)?;
    let mut duplicate = apply(&mut registry, &request)?;
    duplicate.request.key.nonce = Incarnation::from_bytes([110; 16]);
    duplicate.metadata.operation_id =
        catalog_operation_id(duplicate.request.caller, &duplicate.request.key)?;
    duplicate.metadata.key = duplicate.request.key.clone();
    duplicate.metadata.request_digest = duplicate.request.identity()?;
    let plan = FencePlan::new(
        duplicate.proof.service,
        duplicate.proof.gate_generation,
        vec![],
    )?
    .with_worker_obligation(
        duplicate
            .proof
            .worker_obligation
            .clone()
            .context("native census missing")?,
    )?;
    let intent = airk_core::catalog_fences::FenceIntent {
        schema: 1,
        operation_id: duplicate.metadata.operation_id,
        request: duplicate.request.clone(),
        preview_digest: duplicate.preview_digest,
        prepared_digest: Sha256Digest::from_bytes([0; 32]),
        plan,
        stage: airk_core::catalog_fences::FenceStage::Fenced,
        confirmations: vec![],
        worker_confirmations: vec![],
    };
    duplicate.prepared_digest = intent.identity()?;
    duplicate.validate()?;
    registry.connection.execute("INSERT INTO index_operation_receipts VALUES(?1,'catalog_management_fenced','metadata_applied',?2,?3)",
        params![duplicate.metadata.operation_id.to_string(),number(duplicate.metadata.catalog_revision),serde_json::to_vec(&duplicate)?])?;
    assert!(
        registry
            .catalog_index_retirement_evidence(id(&request))
            .is_err()
    );
    Ok(())
}

#[test]
fn completed_native_purge_preserves_retirement_evidence_across_new_same_root_setup() -> Result<()> {
    let (temp, mut registry, original) = fixture()?;
    let request = retire_request(&mut registry, &original)?;
    let index = id(&request);
    let retired = apply(&mut registry, &request)?;
    let before = registry
        .catalog_index_retirement_evidence(index)?
        .context("pre-cleanup retirement proof missing")?;
    let backing = before.index.backing.clone();
    let source = temp.path().join("source").join("preserved.txt");
    std::fs::write(&source, b"source is not cleanup state")?;
    assert!(registry.catalog_policy_status(index)?.is_none());
    assert!(!std::path::Path::new(&backing.data_root).exists());

    // Actual owning cleanup, including its native ancestor-absence proof and
    // committed removed-project identity. No fabricated null FK or cleanup row.
    super::super::super::fixture::purge(&mut registry, index)?;
    assert!(registry.purge_removed_project_turn(backing.binding)?);
    let pointer: Option<String> = registry.connection.query_row(
        "SELECT active_registration FROM index_definitions WHERE id=?1",
        [index.to_string()],
        |row| row.get(0),
    )?;
    assert_eq!(pointer, Some(backing.binding.to_string()));
    assert!(registry.pending_project_removals(None, 1)?.is_empty());
    let after = registry
        .catalog_index_retirement_evidence(index)?
        .context("completed cleanup lost canonical retirement proof")?;
    assert_eq!(before.index.index_data, Some(RemovedIndexData::Retained));
    assert_eq!(
        airk_core::index_catalog::IndexDefinition {
            index_data: None,
            ..before.index.clone()
        },
        after.index
    );
    assert_eq!(after.retirement, retired);
    assert_eq!(after.retirement, before.retirement);
    after.validate()?;
    assert_eq!(std::fs::read(&source)?, b"source is not cleanup state");
    assert!(!std::path::Path::new(&backing.data_root).exists());

    // Canonical native setup of a different backing on the same source clears
    // the mutable old suppression marker. The old exact retained identity must
    // still authenticate its unchanged full fence, without touching source bytes.
    use super::super::super::setup::storage::{NativeSetupPins, prepare_index_storage};
    use airk_core::catalog_setup::{IndexSetupRequest, SetupCompletion, SetupSource, SetupStage};
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let setup = IndexSetupRequest {
        caller: Incarnation::from_bytes([115; 16]),
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([116; 16]),
        },
        expected_catalog_revision: registry
            .catalog_state()?
            .context("catalog missing")?
            .revision,
        name: "New same-source index".into(),
        registration: ProjectRegistration::new(
            backing.root.clone(),
            temp.path()
                .canonicalize()?
                .join("new-data")
                .to_str()
                .unwrap()
                .into(),
            "replacement".into(),
        )?,
        sources: vec![SetupSource {
            canonical_path: backing.root.clone(),
            aliases: vec![],
            owner: true,
        }],
        setup_watch: false,
        exclusions: vec![],
        moves: None,
        generated_files: None,
    };
    let reserved = registry.reserve_index_setup(&setup)?;
    assert!(!registry.project_was_removed(backing.binding)?);
    fn directory_pin(path: &std::path::Path) -> Result<std::fs::File> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
                FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
            };
            options
                .access_mode(FILE_TRAVERSE | FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        }
        Ok(options.open(path)?)
    }
    let data = std::path::Path::new(&setup.registration.data_root);
    let pins = NativeSetupPins::from_native_review(
        directory_pin(data.parent().unwrap())?,
        None,
        vec![directory_pin(std::path::Path::new(&backing.root))?],
    );
    let control = registry.root.clone();
    let prepared =
        prepare_index_storage(&registry, &control, &reserved, pins)?.record(&mut registry)?;
    let ready = registry.complete_index_setup(
        setup.caller,
        &setup.key,
        prepared.request_digest,
        &SetupCompletion {
            legacy_adoption: None,
            prepared_digest: prepared.preparation.as_ref().unwrap().digest,
            expected_catalog_revision: prepared.catalog_revision,
            expected_source_revision: prepared.source_revision,
            exclusions: None,
        },
        None,
    )?;
    assert_eq!(ready.stage, SetupStage::Ready);
    assert_eq!(
        registry.get(setup.registration.binding)?.registration,
        setup.registration
    );
    assert_eq!(
        registry
            .catalog_index_retirement_evidence(index)?
            .context("new setup lost old proof")?
            .retirement,
        retired
    );
    assert_eq!(std::fs::read(&source)?, b"source is not cleanup state");
    assert!(
        registry.register_with_setup(&backing, None).is_err(),
        "retained tombstone became registration authority"
    );
    Ok(())
}

#[test]
fn policy_retirement_cleanup_keeps_strict_retained_registration_evidence() -> Result<()> {
    use airk_core::{
        index_catalog::{DenyId, PathScope, ScopeAtom},
        source_policy::{PolicyChange, SourcePolicy},
    };
    let (_temp, mut registry, original) = fixture()?;
    let index = match &original.operation {
        CatalogOperation::BeginIndexSourceChange { id, .. } => *id,
        _ => unreachable!(),
    };
    let definition = super::super::super::operations::index_record(&registry.connection, index)?;
    let roots = super::super::super::policy::source_roots(&registry.connection, index)?;
    let selector = ScopeAtom {
        source_root_id: roots[0].id,
        kind: PathScope::Exact,
        path: "private.rs".into(),
    };
    let rule_id = DenyId::from_identity(Incarnation::from_bytes([112; 16]));
    let policy = SourcePolicy::initial_trim(&definition, roots, rule_id, selector.clone())?;
    let operation = catalog_operation_id(original.caller, &original.key)?;
    let change = CatalogRequest {
        operation: CatalogOperation::ChangeIndexPolicy {
            id: index,
            expected_source_revision: definition.source_revision,
            expected_policy_epoch: 0,
            expected_policy_digest: None,
            change: PolicyChange::Trim { rule_id, selector },
            engine_identity: Sha256Digest::from_bytes([113; 32]),
            configuration: Box::new(ConfigurationRequest {
                prepare: false,
                incarnation: original.key.namespace,
                settings: definition.backing.binding,
                configuration: ProjectConfiguration::ApplySourcePolicy {
                    policy: Box::new(policy),
                    operation_id: operation,
                },
            }),
        },
        ..original.clone()
    };
    let preview = registry.catalog_preview(&change)?.identity()?;
    let plan = FencePlan::new(Incarnation::from_bytes([114; 16]), 1, vec![])?
        .with_worker_obligation(airk_core::catalog_fences::WorkerDrainObligation {
            index_id: index,
            backing: definition.backing.binding,
            workers: vec![],
            providers: vec![],
        })?;
    let FencePreparation::Prepared(intent) =
        registry.catalog_prepare_fence(&change, preview, &plan)?
    else {
        anyhow::bail!("fresh policy fence required");
    };
    registry.catalog_record_fence_confirmations(
        change.caller,
        &change.key,
        intent.prepared_digest,
        &[],
    )?;
    registry.catalog_apply_fenced(&change, preview, intent.prepared_digest)?;
    let request = retire_request(&mut registry, &original)?;
    let retired = apply(&mut registry, &request)?;
    super::super::super::fixture::purge(&mut registry, index)?;
    assert!(registry.purge_removed_project_turn(definition.backing.binding)?);
    let evidence = registry
        .catalog_index_retirement_evidence(index)?
        .context("retained policy proof missing")?;
    assert_eq!(evidence.retirement, retired);
    assert!(registry.catalog_policy_status(index)?.is_some());
    let pointer: Option<String> = registry.connection.query_row(
        "SELECT active_registration FROM index_definitions WHERE id=?1",
        [index.to_string()],
        |row| row.get(0),
    )?;
    assert_eq!(pointer, Some(definition.backing.binding.to_string()));
    // A cleanup record is not permission to ignore inconsistent retained state.
    registry.connection.execute(
        "UPDATE projects SET paused=0 WHERE binding=?1",
        [definition.backing.binding.to_string()],
    )?;
    assert!(registry.catalog_index_retirement_evidence(index).is_err());
    Ok(())
}

#[test]
fn historical_purged_registration_requires_exact_surviving_cleanup_marker() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let request = retire_request(&mut registry, &original)?;
    let index = id(&request);
    let retired = apply(&mut registry, &request)?;
    let backing = registry
        .catalog_index_retirement_evidence(index)?
        .unwrap()
        .index
        .backing;
    super::super::super::fixture::purge(&mut registry, index)?;
    assert!(registry.purge_removed_project_turn(backing.binding)?);
    // Model only the old implementation's final SQL deletion after actual purge;
    // the positive cleanup marker was produced by the real owning transaction.
    registry.connection.execute(
        "DELETE FROM projects WHERE binding=?1",
        [backing.binding.to_string()],
    )?;
    assert_eq!(
        registry
            .catalog_index_retirement_evidence(index)?
            .context("historical proof missing")?
            .retirement,
        retired
    );
    let removed: (String, i64) = registry.connection.query_row(
        "SELECT root_identity,removed_ms FROM service_removed_projects WHERE binding=?1",
        [backing.binding.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    registry.connection.execute(
        "DELETE FROM service_removed_projects WHERE binding=?1",
        [backing.binding.to_string()],
    )?;
    assert!(registry.catalog_index_retirement_evidence(index).is_err());
    registry.connection.execute(
        "INSERT INTO service_removed_projects VALUES(?1,?2,?3)",
        params![
            backing.binding.to_string(),
            Sha256Digest::from_bytes([111; 32]).to_string(),
            removed.1
        ],
    )?;
    assert!(registry.catalog_index_retirement_evidence(index).is_err());
    registry.connection.execute(
        "UPDATE service_removed_projects SET root_identity=?1 WHERE binding=?2",
        params![removed.0, backing.binding.to_string()],
    )?;
    assert_eq!(
        registry
            .catalog_index_retirement_evidence(index)?
            .unwrap()
            .retirement,
        retired
    );
    Ok(())
}

fn prune_pass(registry: &mut ServiceRegistry) -> Result<bool> {
    let tx = registry
        .connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let rotate = super::super::super::record_pruning::prune(&tx)?;
    tx.commit()?;
    Ok(rotate)
}

fn exists(registry: &ServiceRegistry, sql: &str, id: &str) -> Result<bool> {
    Ok(registry
        .connection
        .query_row(&format!("SELECT EXISTS({sql})"), [id], |row| row.get(0))?)
}

/// Record cleanups of 23 November 2026, item 3: a tombstoned definition is
/// deleted once its retirement cleanup is acknowledged and the cleanup
/// identity is recorded, and only then does its retirement fence become
/// prunable history. Before cleanup both are kept.
#[test]
fn acknowledged_retirement_cleanup_deletes_the_tombstone_and_frees_its_fence() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let request = retire_request(&mut registry, &original)?;
    let index = id(&request);
    let retired = apply(&mut registry, &request)?;
    let fence = retired.metadata.operation_id.to_string();
    let backing = registry
        .catalog_index_retirement_evidence(index)?
        .context("retirement proof missing")?
        .index
        .backing;
    let tombstone = "SELECT 1 FROM index_definitions WHERE id=?1";
    let receipt = "SELECT 1 FROM index_operation_receipts WHERE id=?1";
    // Before the physical cleanup: the tombstone, its proof and its fence stay,
    // even through a receipt pass that keeps no history.
    prune_pass(&mut registry)?;
    let tx = registry.connection.unchecked_transaction()?;
    super::super::super::record_pruning::prune_receipts(&tx, 0)?;
    tx.commit()?;
    assert!(exists(&registry, tombstone, &index.to_string())?);
    assert!(exists(&registry, receipt, &fence)?);
    assert!(registry.catalog_index_retirement_evidence(index)?.is_some());

    // The owning cleanup commits and records the cleanup identity.
    super::super::super::fixture::purge(&mut registry, index)?;
    assert!(registry.purge_removed_project_turn(backing.binding)?);
    assert!(registry.project_was_removed(backing.binding)?);
    prune_pass(&mut registry)?;
    assert!(!exists(&registry, tombstone, &index.to_string())?);
    assert!(!exists(
        &registry,
        "SELECT 1 FROM index_sources WHERE index_id=?1",
        &index.to_string()
    )?);
    assert!(!exists(
        &registry,
        "SELECT 1 FROM projects WHERE binding=?1",
        &backing.binding.to_string()
    )?);
    // The removal history stays: it still suppresses the removed source.
    assert!(registry.project_was_removed(backing.binding)?);
    assert!(registry.catalog_index_retirement_evidence(index)?.is_none());
    // The fence is now ordinary history, and a pass that keeps none prunes it.
    assert!(exists(&registry, receipt, &fence)?);
    let tx = registry.connection.unchecked_transaction()?;
    assert!(super::super::super::record_pruning::prune_receipts(&tx, 0)? >= 1);
    tx.commit()?;
    assert!(!exists(&registry, receipt, &fence)?);
    Ok(())
}

/// The refusal that a purge review gives in the present state.
fn purge_refusal(registry: &mut ServiceRegistry, index: IndexId) -> Result<IndexPurgeRefused> {
    let request = super::super::super::fixture::purge_request(registry, index, 92)?;
    let error = registry
        .catalog_preview(&request)
        .expect_err("nothing to purge");
    error
        .downcast_ref::<IndexPurgeRefused>()
        .copied()
        .context("an untyped purge refusal")
}

#[test]
fn a_removed_folder_keeps_its_index_until_a_reviewed_purge() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let request = retire_request(&mut registry, &original)?;
    let index = id(&request);
    assert_eq!(
        purge_refusal(&mut registry, index)?,
        IndexPurgeRefused::NotRemoved
    );
    let backing = index_record(&registry.connection, index)?.backing;
    let data = std::path::Path::new(&backing.data_root);
    std::fs::create_dir_all(data)?;
    crate::service::data_scope::bind(data, &registry.root, registry.incarnation()?)?;
    drop(crate::service::collection::Collection::initialize(
        data,
        &backing.root,
        &backing.collection,
        Incarnation::from_bytes([61; 16]),
    )?);
    let directory = data.join("collections-1.4").join(&backing.collection);
    let owner = directory.join("service-owner.json");
    let source = std::path::Path::new(&backing.root).join("preserved.txt");
    std::fs::write(&source, b"never touched")?;

    apply(&mut registry, &request)?;
    // Nothing is scheduled for deletion, however often the owner looks.
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    assert!(registry.purge_removed_project_turn(backing.binding)?);
    assert!(owner.is_file());
    assert!(!registry.project_was_removed(backing.binding)?);
    let removed = index_record(&registry.connection, index)?;
    assert_eq!(removed.index_data, Some(RemovedIndexData::Retained));

    // The review counts exactly the files of this index.
    let mut expected = (0, 0);
    let mut pending = vec![directory.clone()];
    while let Some(path) = pending.pop() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            } else {
                expected.0 += 1;
                expected.1 += entry.metadata()?.len();
            }
        }
    }
    assert!(expected.0 > 0 && expected.1 > 0);
    let purge = super::super::super::fixture::purge_request(&mut registry, index, 93)?;
    let preview = registry.catalog_preview(&purge)?;
    assert_eq!(
        serde_json::to_value(&preview.retained_index)?,
        serde_json::json!([{
            "data_root": backing.data_root,
            "collection": backing.collection,
            "files": expected.0,
            "bytes": expected.1,
            "complete": true,
        }])
    );
    assert!(preview.file_data_changes && !preview.authority_fence_required);
    let [CatalogItem::Index(before)] = preview.before.as_slice() else {
        anyhow::bail!("purge review before");
    };
    let [CatalogItem::Index(after)] = preview.after.as_slice() else {
        anyhow::bail!("purge review after");
    };
    assert_eq!(before.index_data, Some(RemovedIndexData::Retained));
    assert_eq!(after.index_data, Some(RemovedIndexData::Purging));
    assert_eq!(before.definition_revision, after.definition_revision);
    // A review writes nothing, and one that no longer matches is refused.
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    let extra = directory.join("written-after-the-review");
    std::fs::write(&extra, b"1")?;
    assert!(registry.catalog_apply(&purge, preview.identity()?).is_err());
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    std::fs::remove_file(&extra)?;

    let receipt = registry.catalog_apply(&purge, preview.identity()?)?;
    assert!(!receipt.authority_fence_required);
    assert_eq!(
        registry.catalog_apply(&purge, preview.identity()?)?,
        receipt
    );
    assert_eq!(
        registry.pending_project_removals(None, 32)?,
        std::slice::from_ref(&backing)
    );
    assert_eq!(
        purge_refusal(&mut registry, index)?,
        IndexPurgeRefused::Pending
    );
    for _ in 0..16 {
        if registry.purge_removed_project_turn(backing.binding)? {
            break;
        }
    }
    assert!(!owner.try_exists()?);
    assert!(registry.project_removal_complete(backing.binding)?);
    assert_eq!(index_record(&registry.connection, index)?.index_data, None);
    assert_eq!(
        purge_refusal(&mut registry, index)?,
        IndexPurgeRefused::AlreadyPurged
    );
    assert_eq!(std::fs::read(&source)?, b"never touched");
    // Later cleanup of the history may drop the definition as well.
    prune_pass(&mut registry)?;
    let gone = CatalogRequest {
        expected_catalog_revision: super::super::super::state(&registry.connection)?.revision,
        key: RequestKey {
            nonce: Incarnation::from_bytes([94; 16]),
            ..purge.key.clone()
        },
        ..purge
    };
    let error = registry
        .catalog_preview(&gone)
        .expect_err("the definition is gone");
    assert_eq!(
        error.downcast_ref::<IndexPurgeRefused>(),
        Some(&IndexPurgeRefused::AlreadyPurged),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn a_folder_that_is_gone_from_the_disk_is_cleaned_up_without_a_purge() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let mut request = retire_request(&mut registry, &original)?;
    let index = id(&request);
    let binding = index_record(&registry.connection, index)?.backing.binding;
    let (registration_epoch, configuration_epoch): (i64, i64) = registry.connection.query_row(
        "SELECT p.epoch,coalesce((SELECT configuration_epoch FROM service_watch WHERE project=p.binding),0) FROM projects p WHERE p.binding=?1",
        [binding.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let CatalogOperation::RetireIndex { reason, .. } = &mut request.operation else {
        unreachable!()
    };
    *reason = IndexRetirementReason::ConfirmedMissingSource {
        registration_epoch: u64::try_from(registration_epoch)?,
        configuration_epoch: u64::try_from(configuration_epoch)?,
    };
    apply(&mut registry, &request)?;
    assert_eq!(registry.pending_project_removals(None, 32)?.len(), 1);
    assert_eq!(
        purge_refusal(&mut registry, index)?,
        IndexPurgeRefused::Pending
    );
    Ok(())
}

#[test]
fn retained_storage_refuses_a_new_folder_until_it_is_purged() -> Result<()> {
    use airk_core::catalog_setup::{IndexSetupRequest, SetupSource};

    let (temp, mut registry, original) = fixture()?;
    let retirement = retire_request(&mut registry, &original)?;
    let index = id(&retirement);
    apply(&mut registry, &retirement)?;
    let backing = index_record(&registry.connection, index)?.backing;
    let other = temp.path().canonicalize()?.join("extra");
    // The same folder again, and another folder with the same storage.
    for root in [backing.root.clone(), other.to_str().unwrap().to_owned()] {
        let (namespace, epoch) = registry.request_epoch()?;
        let setup = IndexSetupRequest {
            caller: retirement.caller,
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([95; 16]),
            },
            expected_catalog_revision: super::super::super::state(&registry.connection)?.revision,
            name: "Again".into(),
            registration: ProjectRegistration::new(
                root.clone(),
                backing.data_root.clone(),
                backing.collection.clone(),
            )?,
            sources: vec![SetupSource {
                canonical_path: root,
                aliases: vec![],
                owner: true,
            }],
            setup_watch: false,
            exclusions: vec![],
            moves: None,
            generated_files: None,
        };
        for error in [
            registry.preflight_index_setup_storage(&setup).unwrap_err(),
            registry.reserve_index_setup(&setup).unwrap_err(),
        ] {
            assert_eq!(
                error.downcast_ref::<IndexSetupConflict>(),
                Some(&IndexSetupConflict::RetainedStorage),
                "{error:#}"
            );
        }
    }
    Ok(())
}

/// The turn proves whose files these are before it changes anything, also the
/// share of the storage limit that the folder had.
#[test]
fn a_collection_of_another_owner_keeps_its_files_and_its_storage_limit() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let request = retire_request(&mut registry, &original)?;
    let index = id(&request);
    let backing = index_record(&registry.connection, index)?.backing;
    let data = std::path::Path::new(&backing.data_root);
    std::fs::create_dir_all(data)?;
    crate::service::data_scope::bind(data, &registry.root, registry.incarnation()?)?;
    drop(crate::service::collection::Collection::initialize(
        data,
        &backing.root,
        &backing.collection,
        Incarnation::from_bytes([62; 16]),
    )?);
    let quota = crate::quota::Quota::open_service(data)?;
    let mut limits = quota.policy()?;
    limits
        .collections
        .insert(backing.collection.clone(), 64 << 20);
    quota.configure(limits.clone())?;
    apply(&mut registry, &request)?;
    super::super::super::fixture::purge(&mut registry, index)?;

    let owner = data
        .join("collections-1.4")
        .join(&backing.collection)
        .join("service-owner.json");
    let ours = std::fs::read(&owner)?;
    let mut foreign: serde_json::Value = serde_json::from_slice(&ours)?;
    foreign["collection"] = "another".into();
    let foreign = serde_json::to_vec(&foreign)?;
    std::fs::write(&owner, &foreign)?;
    assert!(
        registry
            .purge_removed_project_turn(backing.binding)
            .is_err()
    );
    assert_eq!(std::fs::read(&owner)?, foreign);
    assert_eq!(
        quota.policy()?.collections.get(&backing.collection),
        limits.collections.get(&backing.collection)
    );
    std::fs::write(&owner, ours)?;
    for _ in 0..16 {
        if registry.purge_removed_project_turn(backing.binding)? {
            break;
        }
    }
    assert!(!owner.try_exists()?);
    assert!(
        !quota
            .policy()?
            .collections
            .contains_key(&backing.collection)
    );
    Ok(())
}

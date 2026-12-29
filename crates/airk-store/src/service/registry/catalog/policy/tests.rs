// SPDX-License-Identifier: Apache-2.0
//! Isolated metadata/failure fixtures. Fake worker census here exercises Store
//! invariants only; actual native admission is covered by process integrations.
use super::*;
use airk_core::{
    catalog_fences::{FencePlan, FencePreparation, WorkerDrainObligation},
    catalog_management::CatalogRequest,
    identity::RevisionToken,
    index_catalog::{CatalogRevision, DenyId, PathScope, ScopeAtom, SourceRootId},
    service::{ProjectRegistration, RequestKey},
    service_configuration::ConfigurationRequest,
};

mod folders;
mod size;

fn fixture() -> Result<(tempfile::TempDir, ServiceRegistry, CatalogRequest)> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    let source = base.join("source");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(base.join("control"))?;
    std::fs::write(source.join("private.rs"), "pub struct Private;\n")?;
    let registration = ProjectRegistration::new(
        source.to_str().unwrap().into(),
        base.join("data").to_str().unwrap().into(),
        "policy-unit".into(),
    )?;
    let registry = ServiceRegistry::open(&base.join("control"), Incarnation::from_bytes([1; 16]))?;
    let mut registry = registry;
    registry.register(&registration)?;
    super::super::fixture::admit(&registry.connection, true, 1)?;
    let id = IndexId::from_identity(Incarnation::from_bytes([4; 16]));
    registry.connection.execute("INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,'Policy fixture',1,1,0,NULL,0,'complete')",params![id.to_string(),registration.binding.to_string(),registration.root,registration.data_root,registration.collection])?;
    let root = SourceRootId::from_identity(Incarnation::from_bytes([5; 16]));
    registry.connection.execute(
        "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
        params![root.to_string(), id.to_string(), registration.root],
    )?;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let caller = Incarnation::from_bytes([6; 16]);
    let key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([7; 16]),
    };
    let operation_id = airk_core::catalog_management::catalog_operation_id(caller, &key)?;
    let selector = ScopeAtom {
        source_root_id: root,
        kind: PathScope::Exact,
        path: "private.rs".into(),
    };
    let rule_id = DenyId::from_identity(Incarnation::from_bytes([8; 16]));
    let policy = SourcePolicy::initial_trim(
        &index_record(&registry.connection, id)?,
        source_roots(&registry.connection, id)?,
        rule_id,
        selector.clone(),
    )?;
    let request = CatalogRequest {
        caller,
        key,
        expected_catalog_revision: CatalogRevision::INITIAL,
        operation: CatalogOperation::ChangeIndexPolicy {
            id,
            expected_source_revision: CatalogRevision::INITIAL,
            expected_policy_epoch: 0,
            expected_policy_digest: None,
            change: PolicyChange::Trim { rule_id, selector },
            engine_identity: Sha256Digest::from_bytes([9; 32]),
            configuration: Box::new(ConfigurationRequest {
                prepare: false,
                incarnation: namespace,
                settings: registration.binding,
                configuration: ProjectConfiguration::ApplySourcePolicy {
                    policy: Box::new(policy),
                    operation_id,
                },
            }),
        },
    };
    request.validate()?;
    Ok((temp, registry, request))
}
fn index(request: &CatalogRequest) -> IndexId {
    match &request.operation {
        CatalogOperation::ChangeIndexPolicy { id, .. }
        | CatalogOperation::RetireIndex { id, .. } => *id,
        _ => unreachable!(),
    }
}
fn apply(registry: &mut ServiceRegistry, request: &CatalogRequest) -> Result<()> {
    let digest = registry.catalog_preview(request)?.identity()?;
    let id = index(request);
    let backing = index_record(&registry.connection, id)?.backing.binding;
    let plan = FencePlan::new(Incarnation::from_bytes([10; 16]), 1, vec![])?
        .with_worker_obligation(WorkerDrainObligation {
            index_id: id,
            backing,
            workers: vec![],
            providers: vec![],
        })?;
    let FencePreparation::Prepared(intent) =
        registry.catalog_prepare_fence(request, digest, &plan)?
    else {
        anyhow::bail!("fresh fence expected");
    };
    registry.catalog_record_fence_confirmations(
        request.caller,
        &request.key,
        intent.prepared_digest,
        &[],
    )?;
    let receipt = registry.catalog_apply_fenced(request, digest, intent.prepared_digest)?;
    assert_eq!(
        registry.catalog_apply_fenced(request, digest, intent.prepared_digest)?,
        receipt
    );
    Ok(())
}

fn next_policy_request(
    registry: &ServiceRegistry,
    original: &CatalogRequest,
    change: PolicyChange,
    nonce: u8,
) -> Result<CatalogRequest> {
    let id = index(original);
    let current = registry
        .catalog_policy_status(id)?
        .context("current policy unavailable")?;
    let after = current
        .policy
        .preview_change(current.policy.identity()?, change.clone())?
        .after;
    let CatalogOperation::ChangeIndexPolicy {
        configuration,
        engine_identity,
        ..
    } = &original.operation
    else {
        unreachable!()
    };
    let key = RequestKey {
        nonce: Incarnation::from_bytes([nonce; 16]),
        ..original.key.clone()
    };
    let operation_id = airk_core::catalog_management::catalog_operation_id(original.caller, &key)?;
    let mut configuration = configuration.clone();
    configuration.configuration = ProjectConfiguration::ApplySourcePolicy {
        policy: Box::new(after),
        operation_id,
    };
    let request = CatalogRequest {
        caller: original.caller,
        key,
        expected_catalog_revision: super::super::state(&registry.connection)?.revision,
        operation: CatalogOperation::ChangeIndexPolicy {
            id,
            expected_source_revision: index_record(&registry.connection, id)?.source_revision,
            expected_policy_epoch: current.policy.epoch.get(),
            expected_policy_digest: Some(current.policy.identity()?),
            change,
            configuration,
            engine_identity: *engine_identity,
        },
    };
    request.validate()?;
    Ok(request)
}

#[test]
fn preview_rolls_back_layout_policy_and_job_and_apply_commits_together() -> Result<()> {
    let (temp, mut registry, request) = fixture()?;
    let id = index(&request);
    let source = temp.path().join("source/private.rs");
    let original = std::fs::read(&source)?;
    let before = super::super::schema_digest(&registry.connection)?;
    let preview = registry.catalog_preview(&request)?;
    assert!(preview.authority_fence_required && preview.file_data_changes);
    let impact = preview.source_policy_impact.as_ref().unwrap();
    assert_eq!(impact.target.path, "private.rs");
    assert_eq!(impact.target.kind, PathScope::Exact);
    assert!(
        impact.affected_artifacts.is_none()
            && impact.affected_vectors.is_none()
            && impact.affected_facts.is_none()
            && impact.affected_relationships.is_none()
    );
    assert_eq!(super::super::schema_digest(&registry.connection)?, before);
    assert_eq!(
        super::super::state(&registry.connection)?.policy_contract,
        0
    );
    assert!(registry.catalog_policy_status(id)?.is_none());
    let jobs: i64 =
        registry
            .connection
            .query_row("SELECT count(*) FROM service_jobs", [], |row| row.get(0))?;
    assert_eq!(jobs, 0);
    assert!(
        registry
            .catalog_apply(&request, preview.identity()?)
            .is_err()
    );
    apply(&mut registry, &request)?;
    let snapshot = registry.catalog_policy_status(id)?.unwrap();
    assert_eq!(
        super::super::state(&registry.connection)?.policy_contract,
        1
    );
    assert_eq!(snapshot.policy.epoch, CatalogRevision::INITIAL);
    assert!(snapshot.application.is_none());
    assert_eq!(registry.job(snapshot.job)?.state, JobState::Pending);
    assert!(
        !snapshot
            .policy
            .allows_canonical(snapshot.policy.roots[0].id, "private.rs")
    );
    assert_eq!(
        registry
            .configuration_work(snapshot.job)?
            .unwrap()
            .request
            .configuration,
        ProjectConfiguration::ApplySourcePolicy {
            policy: Box::new(snapshot.policy.clone()),
            operation_id: snapshot.operation_id
        }
    );
    assert!(
        registry
            .catalog_record_policy_job(id, snapshot.operation_id)
            .is_err()
    );
    assert!(
        registry
            .watch(snapshot.policy.owner_binding)?
            .configuration_epoch
            > 0
    );
    assert_eq!(std::fs::read(source)?, original);
    Ok(())
}

#[test]
fn malformed_work_and_stale_epoch_never_commit_a_policy_or_queue_job() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let mut changed = request.clone();
    if let CatalogOperation::ChangeIndexPolicy { configuration, .. } = &mut changed.operation {
        let ProjectConfiguration::ApplySourcePolicy { policy, .. } =
            &mut configuration.configuration
        else {
            unreachable!()
        };
        policy.denies[0].path = "different.rs".into();
    }
    assert!(registry.catalog_preview(&changed).is_err());
    changed = request.clone();
    if let CatalogOperation::ChangeIndexPolicy {
        expected_policy_epoch,
        ..
    } = &mut changed.operation
    {
        *expected_policy_epoch = 1;
    }
    assert!(registry.catalog_preview(&changed).is_err());
    assert!(registry.catalog_source_policy(index(&request))?.is_none());
    assert_eq!(
        super::super::state(&registry.connection)?.policy_contract,
        0
    );
    Ok(())
}

#[test]
fn reviewed_unblock_can_supersede_only_a_terminal_failed_pending_removal() -> Result<()> {
    for outcome in [
        JobOutcome::Failed {
            code: "unsupported_source_case_mode".into(),
        },
        JobOutcome::Canceled,
    ] {
        let (temp, mut registry, original) = fixture()?;
        let source = temp.path().join("source/private.rs");
        let source_before = std::fs::read(&source)?;
        apply(&mut registry, &original)?;
        let id = index(&original);
        let pending = registry.catalog_policy_status(id)?.unwrap();
        assert!(pending.application.is_none());
        let unblock = next_policy_request(
            &registry,
            &original,
            PolicyChange::Unblock {
                rule_id: pending.policy.denies[0].rule_id,
            },
            50,
        )?;
        assert!(
            registry.catalog_preview(&unblock).is_err(),
            "an accepted pending removal cannot be unblocked while it is still pending or running"
        );
        let state = match &outcome {
            JobOutcome::Failed { .. } => "failed",
            JobOutcome::Canceled => "canceled",
            _ => unreachable!(),
        };
        registry.connection.execute(
            "UPDATE service_jobs SET state=?1,outcome=?2 WHERE id=?3",
            params![
                state,
                serde_json::to_vec(&outcome)?,
                pending.job.to_string()
            ],
        )?;
        let additional_trim = next_policy_request(
            &registry,
            &original,
            PolicyChange::Trim {
                rule_id: DenyId::from_identity(Incarnation::from_bytes([51; 16])),
                selector: ScopeAtom {
                    source_root_id: pending.policy.roots[0].id,
                    kind: PathScope::Exact,
                    path: "other.rs".into(),
                },
            },
            51,
        )?;
        assert!(
            registry.catalog_preview(&additional_trim).is_err(),
            "terminal failure permits only the separately reviewed unblock escape"
        );
        let ordinary_key = RequestKey {
            nonce: Incarnation::from_bytes([52; 16]),
            ..original.key.clone()
        };
        assert!(
            registry
                .enqueue(
                    pending.policy.owner_binding,
                    original.caller,
                    &ordinary_key,
                    JobKind::Rebuild
                )
                .is_err(),
            "rebuild cannot implicitly bypass a failed removal (Decision 197 allows Refresh to resume the policy job only)"
        );
        let review = registry.catalog_preview(&unblock)?;
        assert_eq!(
            review.source_policy_impact.as_ref().unwrap().target.path,
            "private.rs"
        );
        assert!(review.file_data_changes);
        assert_eq!(
            registry.catalog_policy_status(id)?.unwrap().policy,
            pending.policy,
            "preview never lifts the deny"
        );
        apply(&mut registry, &unblock)?;
        let current = registry.catalog_policy_status(id)?.unwrap();
        assert_eq!(current.policy.epoch, CatalogRevision::INITIAL.next()?);
        assert!(current.policy.denies.is_empty());
        assert_eq!(current.policy.roots, pending.policy.roots);
        assert!(
            current.application.is_none(),
            "the new epoch still needs its own native attestation; unblock is not source reindexing"
        );
        assert_ne!(current.operation_id, pending.operation_id);
        assert_ne!(current.job, pending.job);
        assert_eq!(registry.job(current.job)?.state, JobState::Pending);
        assert!(
            require_claim(&registry.connection, pending.job).is_err(),
            "the superseded old operation can no longer claim native work"
        );
        let retry_key = RequestKey {
            nonce: Incarnation::from_bytes([53; 16]),
            ..original.key.clone()
        };
        assert!(
            registry
                .catalog_resume_policy_job(id, pending.operation_id, original.caller, &retry_key)
                .is_err()
        );
        let original_receipt = registry
            .request_receipt(original.caller, &original.key)?
            .0
            .unwrap();
        assert_eq!(original_receipt.id, pending.job);
        assert_eq!(original_receipt.outcome, Some(outcome));
        assert_eq!(registry.catalog_source_policy(id)?.unwrap(), current.policy);
        assert_eq!(std::fs::read(source)?, source_before);
    }
    Ok(())
}

#[test]
fn native_policy_job_runs_paused_and_public_configuration_cannot_bypass_review() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let CatalogOperation::ChangeIndexPolicy {
        configuration,
        engine_identity,
        ..
    } = &request.operation
    else {
        unreachable!()
    };
    let backing = index_record(&registry.connection, index(&request))?
        .backing
        .binding;
    registry.pause(backing, true)?;
    assert!(
        registry
            .enqueue_configuration(
                backing,
                request.caller,
                &request.key,
                configuration,
                *engine_identity
            )
            .is_err()
    );
    apply(&mut registry, &request)?;
    let snapshot = registry.catalog_policy_status(index(&request))?.unwrap();
    assert!(registry.job_runs_while_paused(snapshot.job)?);
    assert!(registry.pending_projects(16)?.contains(&backing));
    assert!(require_claim(&registry.connection, snapshot.job)?);
    Ok(())
}

#[test]
fn policy_job_retry_is_atomic_keyed_and_cannot_reinterpret_the_saved_configuration() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    apply(&mut registry, &request)?;
    let id = index(&request);
    let snapshot = registry.catalog_policy_status(id)?.unwrap();
    let failed = serde_json::to_vec(&JobOutcome::Failed {
        code: "fixture_io_failure".into(),
    })?;
    registry.connection.execute(
        "UPDATE service_jobs SET state='failed',outcome=?1 WHERE id=?2",
        params![failed, snapshot.job.to_string()],
    )?;
    assert_eq!(
        registry
            .catalog_policy_status(id)?
            .unwrap()
            .last_error
            .as_deref(),
        Some("fixture_io_failure")
    );
    let key = RequestKey {
        nonce: Incarnation::from_bytes([11; 16]),
        ..request.key.clone()
    };
    let retry =
        registry.catalog_resume_policy_job(id, snapshot.operation_id, request.caller, &key)?;
    assert_ne!(retry.job, snapshot.job);
    assert_eq!(retry.policy, snapshot.policy);
    assert!(retry.last_error.is_none());
    assert_eq!(
        registry.catalog_resume_policy_job(id, snapshot.operation_id, request.caller, &key)?,
        retry
    );
    assert_eq!(
        registry.configuration_work(retry.job)?,
        registry.configuration_work(snapshot.job)?
    );
    assert!(require_claim(&registry.connection, retry.job)?);
    assert!(
        !super::super::source_change::pinned_jobs(&registry.connection)?.contains(&snapshot.job)
    );
    assert!(super::super::source_change::pinned_jobs(&registry.connection)?.contains(&retry.job));
    Ok(())
}

#[test]
fn replayed_resume_preserves_its_accepted_job_receipt_while_current_status_advances() -> Result<()>
{
    let (_temp, mut registry, request) = fixture()?;
    apply(&mut registry, &request)?;
    let id = index(&request);
    let original = registry.catalog_policy_status(id)?.unwrap();
    let fail = |registry: &ServiceRegistry, job: Sha256Digest| -> Result<()> {
        registry.connection.execute(
            "UPDATE service_jobs SET state='failed',outcome=?1 WHERE id=?2",
            params![
                serde_json::to_vec(&JobOutcome::Failed {
                    code: "fixture_io_failure".into()
                })?,
                job.to_string()
            ],
        )?;
        Ok(())
    };
    fail(&registry, original.job)?;
    let first_key = RequestKey {
        nonce: Incarnation::from_bytes([41; 16]),
        ..request.key.clone()
    };
    let first = registry.catalog_resume_policy_job(
        id,
        original.operation_id,
        request.caller,
        &first_key,
    )?;
    assert_eq!(
        registry
            .request_receipt(request.caller, &first_key)?
            .0
            .unwrap()
            .id,
        first.job
    );
    fail(&registry, first.job)?;
    let second_key = RequestKey {
        nonce: Incarnation::from_bytes([42; 16]),
        ..request.key.clone()
    };
    let second = registry.catalog_resume_policy_job(
        id,
        original.operation_id,
        request.caller,
        &second_key,
    )?;
    assert_ne!(second.job, first.job);
    let before: i64 =
        registry
            .connection
            .query_row("SELECT count(*) FROM service_jobs", [], |row| row.get(0))?;
    let replay = registry.catalog_resume_policy_job(
        id,
        original.operation_id,
        request.caller,
        &first_key,
    )?;
    assert_eq!(
        replay, second,
        "resume status must describe the current policy job, without rolling back its mapping"
    );
    assert_eq!(
        registry
            .request_receipt(request.caller, &first_key)?
            .0
            .unwrap()
            .id,
        first.job,
        "the original accepted request receipt remains bound to its original job"
    );
    assert_eq!(
        registry
            .request_receipt(request.caller, &second_key)?
            .0
            .unwrap()
            .id,
        second.job
    );
    let after: i64 =
        registry
            .connection
            .query_row("SELECT count(*) FROM service_jobs", [], |row| row.get(0))?;
    assert_eq!(
        after, before,
        "an accepted-key replay must not enqueue new work"
    );
    Ok(())
}

#[test]
fn report_identity_and_cleanup_progress_are_validated_before_recording() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    apply(&mut registry, &request)?;
    let current = registry.catalog_policy_status(index(&request))?.unwrap();
    let mut report = SourcePolicyApplyReport {
        observed_unix_ms: 1,
        policy_digest: current.policy.identity()?,
        operation_id: current.operation_id,
        removal_publication: Some(RevisionToken {
            incarnation: Incarnation::from_bytes([12; 16]),
            generation: 2,
            revision: Sha256Digest::from_bytes([13; 32]),
        }),
        no_index: false,
        removed_artifacts: 1,
        retired_components: vec![],
        physical_cleanup_pending: true,
        reclaimed_files: 0,
        reclaimed_bytes: None,
        cleanup_error: Some("fixture_capacity".into()),
    };
    validate_result(
        &registry.connection,
        current.job,
        &serde_json::to_value(&report)?,
    )?;
    report.operation_id = Incarnation::from_bytes([14; 16]);
    assert!(
        validate_result(
            &registry.connection,
            current.job,
            &serde_json::to_value(&report)?
        )
        .is_err()
    );
    report.operation_id = current.operation_id;
    report.physical_cleanup_pending = false;
    assert!(
        validate_result(
            &registry.connection,
            current.job,
            &serde_json::to_value(&report)?
        )
        .is_err()
    );
    assert!(
        registry
            .catalog_policy_status(index(&request))?
            .unwrap()
            .application
            .is_none()
    );
    Ok(())
}

#[test]
fn pending_policy_retains_other_jobs_without_selecting_or_charging_attempts() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    apply(&mut registry, &request)?;
    let current = registry.catalog_policy_status(index(&request))?.unwrap();
    let source = Sha256Digest::from_bytes([30; 32]);
    let verify = Sha256Digest::from_bytes([31; 32]);
    for (id, kind) in [(source, "index"), (verify, "verify")] {
        registry.connection.execute("INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,?3,'pending',0,0)",params![id.to_string(),current.policy.owner_binding.to_string(),kind])?;
    }
    // Model an older accepted FIFO position to prove the policy selector, rather
    // than incidental insertion order, owns admission while removal is pending.
    registry.connection.execute(
        "UPDATE service_jobs SET seq=10000 WHERE id=?1",
        [current.job.to_string()],
    )?;
    assert_eq!(
        registry
            .next_pending_job(current.policy.owner_binding)?
            .unwrap()
            .id,
        current.job
    );
    registry.connection.execute(
        "UPDATE service_jobs SET state='failed',outcome=?1 WHERE id=?2",
        params![
            serde_json::to_vec(&JobOutcome::Failed {
                code: "fixture_interrupted".into()
            })?,
            current.job.to_string()
        ],
    )?;
    assert!(
        registry
            .next_pending_job(current.policy.owner_binding)?
            .is_none()
    );
    assert!(
        !registry
            .pending_projects(16)?
            .contains(&current.policy.owner_binding)
    );
    for id in [source, verify] {
        let job = registry.job(id)?;
        assert_eq!(job.state, JobState::Pending);
        assert_eq!(job.attempts, 0);
    }
    Ok(())
}

#[test]
fn policy_snapshot_survives_reopen_and_disabled_roots() -> Result<()> {
    let (temp, mut registry, request) = fixture()?;
    apply(&mut registry, &request)?;
    let id = index(&request);
    let expected = registry.catalog_policy_status(id)?.unwrap();
    registry.connection.execute(
        "UPDATE index_sources SET enabled=0 WHERE index_id=?1",
        [id.to_string()],
    )?;
    assert_eq!(registry.catalog_policy_status(id)?.unwrap(), expected);
    drop(registry);
    let registry = ServiceRegistry::open(
        &temp.path().join("control"),
        Incarnation::from_bytes([1; 16]),
    )?;
    assert_eq!(registry.catalog_policy_status(id)?.unwrap(), expected);
    assert_eq!(
        std::fs::read(temp.path().join("source/private.rs"))?,
        b"pub struct Private;\n"
    );
    Ok(())
}

#[test]
fn the_source_roots_of_a_registration_are_its_live_enabled_ones() -> Result<()> {
    let (temp, registry, request) = fixture()?;
    let id = index(&request).to_string();
    let source = temp.path().canonicalize()?.join("source");
    let binding = registry.connection.query_row(
        "SELECT legacy_binding FROM index_definitions",
        [],
        |row| row.get::<_, String>(0),
    )?;
    let binding: ProjectBinding = binding.parse()?;
    let listed = |registry: &ServiceRegistry| -> Result<Vec<(String, String)>> {
        Ok(registry
            .catalog_index_sources(binding)?
            .into_iter()
            .map(|source| (source.source_root_id.to_string(), source.original_root))
            .collect())
    };
    let owner = (
        "src_05050505050505050505050505050505".to_owned(),
        source.to_str().unwrap().to_owned(),
    );
    assert_eq!(listed(&registry)?, std::slice::from_ref(&owner));
    assert!(
        registry
            .catalog_index_sources(Sha256Digest::from_bytes([1; 32]))?
            .is_empty()
    );

    let added = "src_06060606060606060606060606060606";
    let path = temp.path().join("added");
    let path = path.to_str().unwrap();
    registry.connection.execute(
        "INSERT INTO index_sources VALUES(?1,?2,?3,0,1)",
        params![added, id, path],
    )?;
    assert_eq!(
        listed(&registry)?,
        [owner.clone(), (added.to_owned(), path.to_owned())]
    );
    registry
        .connection
        .execute("UPDATE index_sources SET enabled=0 WHERE id=?1", [added])?;
    assert_eq!(
        listed(&registry)?,
        [owner],
        "a removed folder has no roster"
    );

    registry.connection.execute(
        "UPDATE index_sources SET enabled=0 WHERE index_id=?1",
        [&id],
    )?;
    assert_eq!(listed(&registry)?, []);
    Ok(())
}

#[test]
fn policy_completion_reserve_absorbs_reports_and_releases_only_after_physical_completion()
-> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    apply(&mut registry, &request)?;
    let id = index(&request);
    let mut snapshot = registry.catalog_policy_status(id)?.unwrap();
    let record_bytes = |registry: &ServiceRegistry| -> Result<i64> {
        Ok(registry.connection.query_row("SELECT length(payload)+length(completion_reserve) FROM index_source_policies WHERE index_id=?1",[id.to_string()],|row|row.get(0))?)
    };
    let reserved = record_bytes(&registry)?;
    snapshot.application = Some(SourcePolicyApplyReport {
        observed_unix_ms: 1,
        policy_digest: snapshot.policy.identity()?,
        operation_id: snapshot.operation_id,
        removal_publication: None,
        no_index: true,
        removed_artifacts: 0,
        retired_components: vec![],
        physical_cleanup_pending: true,
        reclaimed_files: 0,
        reclaimed_bytes: None,
        cleanup_error: Some("e".repeat(1024)),
    });
    snapshot.application_job = Some(snapshot.job);
    write_snapshot(&registry.connection, &snapshot)?;
    assert_eq!(record_bytes(&registry)?, reserved);
    let report = snapshot.application.as_mut().unwrap();
    report.physical_cleanup_pending = false;
    report.cleanup_error = None;
    report.observed_unix_ms = 2;
    write_snapshot(&registry.connection, &snapshot)?;
    assert!(record_bytes(&registry)? < reserved);
    let remaining: i64 = registry.connection.query_row(
        "SELECT length(completion_reserve) FROM index_source_policies WHERE index_id=?1",
        [id.to_string()],
        |row| row.get(0),
    )?;
    assert_eq!(remaining, 0);
    Ok(())
}

#[test]
fn saved_native_results_reconcile_after_restart_and_physical_continuation_observes_once()
-> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    assert!(registry.catalog_reconcile_policy_completions(0).is_err());
    assert!(
        registry
            .catalog_reconcile_policy_completions(16)?
            .is_empty()
    );
    apply(&mut registry, &request)?;
    let id = index(&request);
    let snapshot = registry.catalog_policy_status(id)?.unwrap();
    let mut lease =
        crate::service::ProjectLease::acquire(&registry.root, snapshot.policy.owner_binding)?;
    registry.admit_worker(&mut lease)?;
    registry
        .claim_job_id(&lease, snapshot.job)?
        .context("policy job was not claimed")?;
    let mut report = SourcePolicyApplyReport {
        observed_unix_ms: 1,
        policy_digest: snapshot.policy.identity()?,
        operation_id: snapshot.operation_id,
        removal_publication: None,
        no_index: true,
        removed_artifacts: 0,
        retired_components: vec![],
        physical_cleanup_pending: true,
        reclaimed_files: 0,
        reclaimed_bytes: None,
        cleanup_error: None,
    };
    registry.record_configuration_result(&lease, snapshot.job, &serde_json::to_value(&report)?)?;
    registry.complete_job(
        &lease,
        snapshot.job,
        JobOutcome::Succeeded { revision: None },
    )?;
    // Model loss of the worker after successful result settlement but before its
    // final catalog metadata observation. No source/evidence read repairs this.
    assert!(registry.pending_source_completions(&lease)?.is_empty());
    assert!(
        registry
            .catalog_policy_status(id)?
            .unwrap()
            .application
            .is_none()
    );
    let completed = registry.catalog_reconcile_policy_completions(1)?;
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].application_job, Some(snapshot.job));
    assert!(
        completed[0]
            .application
            .as_ref()
            .unwrap()
            .physical_cleanup_pending
    );
    assert!(
        registry.catalog_reconcile_policy_completions(1)?.is_empty(),
        "an unchanged pending physical receipt must not cause maintenance spin"
    );
    let key = RequestKey {
        nonce: Incarnation::from_bytes([40; 16]),
        ..request.key.clone()
    };
    let continuation =
        registry.catalog_resume_policy_job(id, snapshot.operation_id, request.caller, &key)?;
    assert_ne!(continuation.job, snapshot.job);
    assert_eq!(continuation.application_job, Some(snapshot.job));
    registry
        .claim_job_id(&lease, continuation.job)?
        .context("physical continuation was not claimed")?;
    report.observed_unix_ms = 2;
    report.reclaimed_files = 1;
    report.physical_cleanup_pending = false;
    registry.record_configuration_result(
        &lease,
        continuation.job,
        &serde_json::to_value(&report)?,
    )?;
    registry.complete_job(
        &lease,
        continuation.job,
        JobOutcome::Succeeded { revision: None },
    )?;
    let completed = registry.catalog_reconcile_policy_completions(1)?;
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].application_job, Some(continuation.job));
    assert!(
        !completed[0]
            .application
            .as_ref()
            .unwrap()
            .physical_cleanup_pending
    );
    assert!(registry.catalog_reconcile_policy_completions(1)?.is_empty());
    assert!(registry.pending_source_completions(&lease)?.is_empty());
    assert!(
        super::super::source_change::pinned_jobs(&registry.connection)?.contains(&continuation.job),
        "current policy status still needs its completed job after cleanup"
    );
    Ok(())
}

#[test]
fn retirement_materializes_a_pending_deny_and_preserves_its_exact_status_job() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    apply(&mut registry, &request)?;
    let id = index(&request);
    let before = registry.catalog_policy_status(id)?.unwrap();
    let definition = index_record(&registry.connection, id)?;
    let registration = definition.backing.clone();
    let data = std::path::Path::new(&registration.data_root);
    std::fs::create_dir_all(data)?;
    crate::service::data_scope::bind(data, &registry.root, registry.incarnation()?)?;
    let collection = crate::service::collection::Collection::initialize(
        data,
        &registration.root,
        &registration.collection,
        Incarnation::from_bytes([46; 16]),
    )?;
    let directory = data.join("collections-1.4").join(&registration.collection);
    assert!(crate::current::policy_capsule::PolicyCapsule::load(&directory)?.is_none());
    drop(collection);
    let original_source =
        std::fs::read(std::path::Path::new(&registration.root).join("private.rs"))?;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let retire = CatalogRequest {
        caller: request.caller,
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([47; 16]),
        },
        expected_catalog_revision: super::super::state(&registry.connection)?.revision,
        operation: CatalogOperation::RetireIndex {
            id,
            expected_definition_revision: definition.definition_revision,
            expected_source_revision: definition.source_revision,
            reason: airk_core::catalog_source_change::IndexRetirementReason::Explicit,
        },
    };
    apply(&mut registry, &retire)?;
    assert_eq!(registry.job(before.job)?.state, JobState::Canceled);
    super::super::fixture::purge(&mut registry, id)?;
    let mut complete = false;
    for _ in 0..8 {
        if registry.purge_removed_project_turn(registration.binding)? {
            complete = true;
            break;
        }
    }
    assert!(complete, "admitted policy stranded native retirement");
    let retained = crate::current::policy_capsule::PolicyCapsule::load(&directory)?
        .context("retirement discarded permanent policy")?;
    assert_eq!(retained.policy, before.policy);
    assert!(
        retained.application.is_none(),
        "registry status cannot fabricate native application"
    );
    let observed = registry.catalog_policy_status(id)?.unwrap();
    assert_eq!(observed.policy, before.policy);
    assert_eq!(observed.job, before.job);
    assert_eq!(registry.job(observed.job)?.state, JobState::Canceled);
    assert!(registry.project_was_removed(registration.binding)?);
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    assert!(registry.purge_removed_project_turn(registration.binding)?);
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let fresh_key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([48; 16]),
    };
    assert!(
        registry
            .catalog_resume_policy_job(id, before.operation_id, request.caller, &fresh_key)
            .is_err()
    );
    assert!(
        registry.register(&registration).is_err(),
        "retired backing must not be recreated without its policy"
    );
    assert_eq!(
        std::fs::read(std::path::Path::new(&registration.root).join("private.rs"))?,
        original_source
    );
    let control = registry.root.clone();
    drop(registry);
    let reopened = ServiceRegistry::open_saved(&control)?;
    assert_eq!(
        reopened.catalog_policy_status(id)?.unwrap().policy,
        before.policy
    );
    assert_eq!(reopened.job(before.job)?.state, JobState::Canceled);
    Ok(())
}

#[test]
fn retained_policy_cleanup_receipts_project_only_the_public_code() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    apply(&mut registry, &original)?;
    let id = index(&original);
    let before = registry.catalog_policy_status(id)?.unwrap();
    registry.connection.execute(
        "UPDATE service_jobs SET state='failed',outcome=?1 WHERE id=?2",
        params![
            serde_json::to_vec(&JobOutcome::Failed {
                code: "fixture_io_failure".into()
            })?,
            before.job.to_string()
        ],
    )?;
    let key = RequestKey {
        nonce: Incarnation::from_bytes([101; 16]),
        ..original.key.clone()
    };
    let retry =
        registry.catalog_resume_policy_job(id, before.operation_id, original.caller, &key)?;
    registry.connection.execute(
        "UPDATE service_jobs SET state='succeeded',outcome=?1 WHERE id=?2",
        params![
            serde_json::to_vec(&JobOutcome::Succeeded { revision: None })?,
            retry.job.to_string()
        ],
    )?;
    let raw = "unlink C:/fixture-private/legacy-vector.f32 failed";
    let report = SourcePolicyApplyReport {
        observed_unix_ms: 1,
        policy_digest: before.policy.identity()?,
        operation_id: before.operation_id,
        removal_publication: None,
        no_index: true,
        removed_artifacts: 0,
        retired_components: vec![],
        physical_cleanup_pending: true,
        reclaimed_files: 0,
        reclaimed_bytes: Some(0),
        cleanup_error: Some(raw.into()),
    };
    super::super::super::configuration::write_result(
        &registry.connection,
        retry.job,
        &serde_json::to_vec(&report)?,
    )?;
    registry.catalog_record_policy_job(id, before.operation_id)?;
    let stored = || -> Result<(Vec<u8>, Vec<u8>)> {
        let snapshot = registry.connection.query_row(
            "SELECT payload FROM index_source_policies WHERE index_id=?1",
            [id.to_string()],
            |row| row.get(0),
        )?;
        let result = registry.connection.query_row(
            "SELECT result FROM service_configuration WHERE job=?1",
            [retry.job.to_string()],
            |row| row.get(0),
        )?;
        Ok((snapshot, result))
    };
    let bytes = stored()?;
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let observed = log.clone();
    let (snapshot, receipt, result) = crate::diagnostics::with_private_index_maintenance_log(
        move |error| observed.borrow_mut().push(error.to_string()),
        || -> Result<_> {
            let (receipt, expired) = registry.catalog_policy_resume_receipt(
                id,
                before.operation_id,
                original.caller,
                &key,
            )?;
            assert!(!expired);
            Ok((
                registry.catalog_policy_status(id)?.unwrap(),
                receipt.unwrap(),
                registry.configuration_result(retry.job)?.unwrap(),
            ))
        },
    )?;
    assert_eq!(receipt.source_job, before.job);
    assert_eq!(receipt.job.id, retry.job);
    let mut expected = serde_json::to_value(report)?;
    expected["cleanup_error"] = "current_object_cleanup_failed".into();
    assert_eq!(receipt.result.as_ref(), Some(&expected));
    assert_eq!(result, expected);
    assert_eq!(serde_json::to_value(&snapshot.application)?, expected);
    for response in [
        serde_json::to_value(snapshot)?,
        serde_json::to_value(receipt)?,
        result,
    ] {
        assert!(!serde_json::to_string(&response)?.contains("legacy-vector.f32"));
    }
    assert_eq!(log.borrow().as_slice(), [raw, raw, raw]);
    assert_eq!(stored()?, bytes);
    Ok(())
}

#[test]
fn exact_resume_receipt_survives_policy_supersession_without_replaying_work() -> Result<()> {
    for outcome in [
        JobOutcome::Failed {
            code: "fixture_io_failure".into(),
        },
        JobOutcome::Canceled,
        JobOutcome::Succeeded { revision: None },
    ] {
        let (_temp, mut registry, original) = fixture()?;
        apply(&mut registry, &original)?;
        let id = index(&original);
        let before = registry.catalog_policy_status(id)?.unwrap();
        registry.connection.execute(
            "UPDATE service_jobs SET state='failed',outcome=?1 WHERE id=?2",
            params![
                serde_json::to_vec(&JobOutcome::Failed {
                    code: "fixture_io_failure".into()
                })?,
                before.job.to_string()
            ],
        )?;
        let key = RequestKey {
            nonce: Incarnation::from_bytes([101; 16]),
            ..original.key.clone()
        };
        let retry =
            registry.catalog_resume_policy_job(id, before.operation_id, original.caller, &key)?;
        let state = match &outcome {
            JobOutcome::Failed { .. } => "failed",
            JobOutcome::Canceled => "canceled",
            _ => "succeeded",
        };
        registry.connection.execute(
            "UPDATE service_jobs SET state=?1,outcome=?2 WHERE id=?3",
            params![state, serde_json::to_vec(&outcome)?, retry.job.to_string()],
        )?;
        if state == "succeeded" {
            let report = SourcePolicyApplyReport {
                observed_unix_ms: 1,
                policy_digest: before.policy.identity()?,
                operation_id: before.operation_id,
                removal_publication: None,
                no_index: true,
                removed_artifacts: 0,
                retired_components: vec![],
                physical_cleanup_pending: false,
                reclaimed_files: 0,
                reclaimed_bytes: Some(0),
                cleanup_error: None,
            };
            super::super::super::configuration::write_result(
                &registry.connection,
                retry.job,
                &serde_json::to_vec(&report)?,
            )?;
            registry.catalog_record_policy_job(id, before.operation_id)?;
        }
        let change = if state == "succeeded" {
            PolicyChange::Trim {
                rule_id: DenyId::from_identity(Incarnation::from_bytes([105; 16])),
                selector: ScopeAtom {
                    source_root_id: before.policy.roots[0].id,
                    kind: PathScope::Exact,
                    path: "other.rs".into(),
                },
            }
        } else {
            PolicyChange::Unblock {
                rule_id: before.policy.denies[0].rule_id,
            }
        };
        let successor = next_policy_request(&registry, &original, change, 102)?;
        apply(&mut registry, &successor)?;
        let current = registry.catalog_policy_status(id)?.unwrap();
        assert_ne!(current.operation_id, before.operation_id);
        let jobs: i64 =
            registry
                .connection
                .query_row("SELECT count(*) FROM service_jobs", [], |row| row.get(0))?;
        let (receipt, expired) = registry.catalog_policy_resume_receipt(
            id,
            before.operation_id,
            original.caller,
            &key,
        )?;
        assert!(!expired);
        let receipt = receipt.unwrap();
        assert_eq!(receipt.job.id, retry.job);
        assert_eq!(receipt.job.state, registry.job(retry.job)?.state);
        assert_eq!(
            receipt.configuration,
            registry.configuration_work(retry.job)?.unwrap()
        );
        assert_eq!(receipt.source_job, before.job);
        assert_eq!(receipt.result.is_some(), state == "succeeded");
        assert_eq!(
            registry
                .connection
                .query_row("SELECT count(*) FROM service_jobs", [], |row| row
                    .get::<_, i64>(0))?,
            jobs
        );
        assert_eq!(
            registry.catalog_policy_status(id)?.unwrap().operation_id,
            current.operation_id
        );
        assert!(
            registry
                .catalog_policy_resume_receipt(id, current.operation_id, original.caller, &key)
                .is_err()
        );
        assert!(
            registry
                .catalog_policy_resume_receipt(
                    airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes(
                        [104; 16]
                    )),
                    before.operation_id,
                    original.caller,
                    &key
                )
                .is_err()
        );
        assert!(
            registry
                .catalog_policy_resume_receipt(
                    id,
                    before.operation_id,
                    Incarnation::from_bytes([104; 16]),
                    &key
                )?
                .0
                .is_none()
        );
        assert!(
            registry
                .catalog_policy_resume_receipt(
                    id,
                    before.operation_id,
                    original.caller,
                    &original.key
                )
                .is_err(),
            "an original admission key is not a retry receipt"
        );
        let missing = RequestKey {
            nonce: Incarnation::from_bytes([103; 16]),
            ..key.clone()
        };
        assert!(
            registry
                .catalog_policy_resume_receipt(id, before.operation_id, original.caller, &missing)?
                .0
                .is_none()
        );
        let expired_key = RequestKey {
            epoch: key.epoch + 1,
            ..missing.clone()
        };
        let (absent, expired) = registry.catalog_policy_resume_receipt(
            id,
            before.operation_id,
            original.caller,
            &expired_key,
        )?;
        assert!(absent.is_none() && expired);
        registry.connection.execute(
            "DELETE FROM service_jobs WHERE id=?1",
            [retry.job.to_string()],
        )?;
        let (pruned, _) = registry.catalog_policy_resume_receipt(
            id,
            before.operation_id,
            original.caller,
            &key,
        )?;
        assert!(
            pruned.is_none(),
            "pruned evidence never establishes completion or known no-effect"
        );
    }
    Ok(())
}

#[test]
fn waiting_automatic_check_yields_in_policy_apply_and_resume_while_manual_check_blocks()
-> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let id = index(&request);
    let project = index_record(&registry.connection, id)?.backing.binding;

    // Seed a waiting automatic check (manual = 0, intent present, next_ms = 0).
    let head = crate::current::CurrentToken {
        incarnation: Incarnation::from_bytes([91; 16]),
        sequence: 0,
        digest: Sha256Digest::from_bytes([92; 32]),
    };
    let intent = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "head": head,
        "allowance": 512u64 << 20
    }))?;
    registry.connection.execute(
        "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
         VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
        params![project.to_string(), intent],
    )?;
    let auto_job = registry.enqueue_automatic_audit(
        project,
        1,
        Incarnation::from_bytes([93; 16]),
        Incarnation::from_bytes([94; 16]),
        0,
    )?;
    assert_eq!(registry.job(auto_job.id)?.state, JobState::Pending);

    // 1. Preview succeeds while the automatic check is waiting.
    let preview = registry.catalog_preview(&request)?.identity()?;

    // 2. Rollback safety: a failing policy apply does NOT cancel the waiting automatic check.
    let mut bad_epoch = request.clone();
    if let CatalogOperation::ChangeIndexPolicy {
        expected_policy_epoch,
        ..
    } = &mut bad_epoch.operation
    {
        *expected_policy_epoch = 99;
    }
    assert!(registry.catalog_preview(&bad_epoch).is_err());
    assert_eq!(registry.job(auto_job.id)?.state, JobState::Pending);

    // 3. Apply cancels the waiting automatic check in the same transaction and keeps the cohort enabled.
    apply(&mut registry, &request)?;
    assert_eq!(registry.job(auto_job.id)?.state, JobState::Canceled);
    let (saved_job, saved_intent, saved_next): (Option<String>, Option<Vec<u8>>, i64) =
        registry.connection.query_row(
            "SELECT job, intent, next_ms FROM service_background_audit WHERE project=?1",
            [project.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
    assert_eq!(saved_job, None);
    assert!(
        saved_intent.is_some() && saved_next < i64::MAX,
        "yielding automatic check must stay enabled after policy apply"
    );

    // Settle the policy job with physical_cleanup_pending=true so an automatic
    // check can be queued, then verify catalog_resume_policy_job cancels it.
    let policy_status = registry.catalog_policy_status(id)?.expect("policy status");
    let report = SourcePolicyApplyReport {
        observed_unix_ms: 1,
        policy_digest: policy_status.policy.identity()?,
        operation_id: policy_status.operation_id,
        removal_publication: None,
        no_index: true,
        removed_artifacts: 0,
        retired_components: vec![],
        physical_cleanup_pending: true,
        reclaimed_files: 0,
        reclaimed_bytes: Some(0),
        cleanup_error: Some("deferred_cleanup".into()),
    };
    registry.connection.execute(
        "UPDATE service_jobs SET state='succeeded', outcome=?1 WHERE id=?2",
        params![
            serde_json::to_vec(&airk_core::service::JobOutcome::Succeeded { revision: None })?,
            policy_status.job.to_string()
        ],
    )?;
    super::super::super::configuration::write_result(
        &registry.connection,
        policy_status.job,
        &serde_json::to_vec(&report)?,
    )?;
    registry.catalog_record_policy_job(id, policy_status.operation_id)?;

    // 4. Waiting automatic check also yields to catalog_resume_policy_job.
    let rev: i64 = registry.connection.query_row(
        "SELECT revision FROM service_background_audit WHERE project=?1",
        [project.to_string()],
        |row| row.get(0),
    )?;
    let auto_job2 = registry.enqueue_automatic_audit(
        project,
        u64::try_from(rev)?,
        Incarnation::from_bytes([95; 16]),
        Incarnation::from_bytes([96; 16]),
        0,
    )?;
    let (ns, epoch) = registry.saved_request_epoch()?;
    let resume_key = RequestKey {
        namespace: ns,
        epoch,
        nonce: Incarnation::from_bytes([97; 16]),
    };
    let resumed = registry.catalog_resume_policy_job(
        id,
        policy_status.operation_id,
        request.caller,
        &resume_key,
    )?;
    assert_eq!(registry.job(auto_job2.id)?.state, JobState::Canceled);
    assert_eq!(registry.job(resumed.job)?.state, JobState::Pending);

    // 5. User-started Verify still blocks ChangeIndexPolicy with structured BlockingJob details.
    let (_temp2, mut registry2, request2) = fixture()?;
    let id2 = index(&request2);
    let project2 = index_record(&registry2.connection, id2)?.backing.binding;
    let (ns2, epoch2) = registry2.saved_request_epoch()?;
    let manual_key = RequestKey {
        namespace: ns2,
        epoch: epoch2,
        nonce: Incarnation::from_bytes([98; 16]),
    };
    let manual_verify =
        registry2.enqueue(project2, request2.caller, &manual_key, JobKind::Verify)?;
    let err = registry2.catalog_preview(&request2).unwrap_err();
    let busy = err
        .downcast_ref::<airk_core::catalog_source_change::SourceChangeBusy>()
        .expect("manual verify must return typed SourceChangeBusy");
    assert_eq!(busy.pending_jobs, 1);
    assert_eq!(busy.jobs.len(), 1);
    assert_eq!(busy.jobs[0].id, manual_verify.id);
    assert_eq!(busy.jobs[0].kind, JobKind::Verify);
    assert_eq!(busy.jobs[0].state, JobState::Pending);
    assert!(!busy.jobs[0].automatic);
    let _ = preview;
    Ok(())
}

#[test]
fn pending_policy_cleanup_uses_existing_retry_delay_cap_and_clears_monotonically() -> Result<()> {
    let (temp, mut registry, request) = fixture()?;
    let id = index(&request);
    let project = index_record(&registry.connection, id)?.backing.binding;
    apply(&mut registry, &request)?;
    let policy_status = registry.catalog_policy_status(id)?.unwrap();
    let pending_report = airk_core::catalog_policy::SourcePolicyApplyReport {
        observed_unix_ms: 100,
        policy_digest: policy_status.policy.identity()?,
        operation_id: policy_status.operation_id,
        no_index: true,
        removal_publication: None,
        removed_artifacts: 0,
        retired_components: vec![],
        physical_cleanup_pending: true,
        reclaimed_files: 0,
        reclaimed_bytes: Some(0),
        cleanup_error: Some("current_object_cleanup_failed".into()),
    };
    registry.connection.execute(
        "UPDATE service_jobs SET state='succeeded', outcome=?1 WHERE id=?2",
        params![
            serde_json::to_vec(&airk_core::service::JobOutcome::Succeeded { revision: None })?,
            policy_status.job.to_string()
        ],
    )?;
    super::super::super::configuration::write_result(
        &registry.connection,
        policy_status.job,
        &serde_json::to_vec(&pending_report)?,
    )?;
    let recorded = registry.catalog_record_policy_job(id, policy_status.operation_id)?;
    assert!(
        recorded
            .application
            .as_ref()
            .unwrap()
            .physical_cleanup_pending
    );

    let mut lease = crate::service::ProjectLease::acquire(&registry.root, project)?;
    let _ = temp;
    registry.admit_worker(&mut lease)?;
    // Recording failed pending cleanup uses the existing maintenance retry delay and 3-retry cap.
    let failed_obs = airk_core::service::MaintenanceObservation {
        pending_incarnations: Some(0),
        pending_objects: true,
        objects_checked: false,
        removed_files: 0,
        failed: true,
        observed_unix_ms: 100,
    };
    registry.record_maintenance(&lease, &failed_obs)?;
    let mut now = 1_000u64;
    for attempt in 0..3u8 {
        assert_eq!(registry.due_maintenance(now)?, vec![project]);
        let maintain = registry.enqueue_due_maintenance(
            project,
            Incarnation::from_bytes([120; 16]),
            Incarnation::from_bytes([121 + attempt; 16]),
            now,
        )?;
        // Immediately after enqueue, due_maintenance is gated by next_ms retry delay.
        assert!(registry.due_maintenance(now)?.is_empty());
        assert_eq!(registry.claim_job(&lease)?.unwrap().id, maintain.id);
        registry.record_maintenance(&lease, &failed_obs)?;
        registry.complete_job(
            &lease,
            maintain.id,
            airk_core::service::JobOutcome::Failed {
                code: "owned_retirement_failed".into(),
            },
        )?;
        // Still delayed right at `now`, never spins immediately.
        assert!(registry.due_maintenance(now)?.is_empty());
        now += 3_600_000;
    }
    // After 3 consecutive failures, automatic maintenance stops retrying.
    assert!(registry.due_maintenance(now + 86_400_000)?.is_empty());

    // Once cleanup actually succeeds, catalog_record_policy_cleanup clears the pending flag.
    let cleared_report = airk_core::catalog_policy::SourcePolicyApplyReport {
        observed_unix_ms: 200,
        physical_cleanup_pending: false,
        reclaimed_files: 5,
        reclaimed_bytes: Some(4096),
        cleanup_error: None,
        ..pending_report
    };
    let cleared = registry.catalog_record_policy_cleanup(
        &lease,
        id,
        policy_status.operation_id,
        &cleared_report,
    )?;
    assert!(
        !cleared
            .application
            .as_ref()
            .unwrap()
            .physical_cleanup_pending
    );
    assert_eq!(cleared.application.as_ref().unwrap().reclaimed_files, 5);
    assert!(
        cleared
            .application
            .as_ref()
            .unwrap()
            .cleanup_error
            .is_none()
    );
    Ok(())
}

#[test]
fn service_restart_continues_interrupted_exclusion_until_retry_limit_and_retire_succeeds()
-> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let id = index(&request);
    let binding = index_record(&registry.connection, id)?.backing.binding;
    apply(&mut registry, &request)?;
    let snapshot = registry.catalog_policy_status(id)?.unwrap();
    let policy_job = snapshot.job;
    assert_eq!(registry.job(policy_job)?.state, JobState::Pending);

    // Simulate 3 interrupted runs across service/worker restarts:
    // Attempts 1 and 2 recover back to Pending (exclusion continues automatically);
    // Attempt 3 hits the retry cap and transitions to Failed (configuration_outcome_unknown_reinspect).
    for attempt in 1..=3u32 {
        let mut lease = crate::service::ProjectLease::acquire(&registry.root, binding)?;
        registry.admit_worker(&mut lease)?;
        let claimed = registry
            .claim_job_id(&lease, policy_job)?
            .expect("claim pending policy job");
        assert_eq!(claimed.attempts, attempt);
        assert_eq!(claimed.state, JobState::Running);
        drop(lease);

        // Next worker after service stop / crash runs recovery with a new epoch.
        let mut next_lease = crate::service::ProjectLease::acquire(&registry.root, binding)?;
        registry.admit_worker(&mut next_lease)?;
        registry.recover_committed_jobs(
            &next_lease,
            None,
            crate::service::registry::CommittedScan::Read(None),
        )?;
        let after = registry.job(policy_job)?;
        if attempt < 3 {
            assert_eq!(
                after.state,
                JobState::Pending,
                "interrupted exclusion at attempt {attempt} must continue automatically after restart"
            );
        } else {
            assert_eq!(after.state, JobState::Failed);
            assert_eq!(
                after.outcome,
                Some(JobOutcome::Failed {
                    code: "configuration_outcome_unknown_reinspect".into()
                })
            );
        }
    }

    // Separate folder with a RUNNING exclusion job: RetireIndex still succeeds cleanly.
    let (_temp2, mut registry2, request2) = fixture()?;
    let id2 = index(&request2);
    let def2 = index_record(&registry2.connection, id2)?;
    let binding2 = def2.backing.binding;
    apply(&mut registry2, &request2)?;
    let snap2 = registry2.catalog_policy_status(id2)?.unwrap();
    let mut lease2 = crate::service::ProjectLease::acquire(&registry2.root, binding2)?;
    registry2.admit_worker(&mut lease2)?;
    assert_eq!(
        registry2.claim_job_id(&lease2, snap2.job)?.unwrap().state,
        JobState::Running
    );
    let def2 = index_record(&registry2.connection, id2)?;
    let (ns, epoch) = registry2.saved_request_epoch()?;
    let retire = CatalogRequest {
        caller: request2.caller,
        key: RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([133; 16]),
        },
        expected_catalog_revision: super::super::state(&registry2.connection)?.revision,
        operation: CatalogOperation::RetireIndex {
            id: id2,
            expected_definition_revision: def2.definition_revision,
            expected_source_revision: def2.source_revision,
            reason: airk_core::catalog_source_change::IndexRetirementReason::Explicit,
        },
    };
    apply(&mut registry2, &retire)?;
    assert_eq!(registry2.job(snap2.job)?.state, JobState::Canceled);
    assert!(index_record(&registry2.connection, id2)?.tombstone);
    Ok(())
}

#[test]
fn refresh_resumes_failed_exclusion_change_with_and_without_remaining_rules() -> Result<()> {
    // Case 1: Last exclusion removed (Unblock -> 0 denies), 3 interrupted attempts -> Failed.
    // Refresh (JobKind::Index) must resume the policy job with fresh attempts, accept exact-key
    // replay, and once applied allow ordinary refreshes again (Decision 197 / S7).
    let (_temp, mut registry, trim_request) = fixture()?;
    let id = index(&trim_request);
    let binding = index_record(&registry.connection, id)?.backing.binding;
    apply(&mut registry, &trim_request)?;
    let trim_snap = registry.catalog_policy_status(id)?.unwrap();
    let mut lease = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    registry.admit_worker(&mut lease)?;
    registry.claim_job_id(&lease, trim_snap.job)?.unwrap();
    let trim_report = SourcePolicyApplyReport {
        observed_unix_ms: 100,
        policy_digest: trim_snap.policy.identity()?,
        operation_id: trim_snap.operation_id,
        no_index: false,
        removal_publication: Some(RevisionToken {
            incarnation: Incarnation::from_bytes([140; 16]),
            generation: 1,
            revision: Sha256Digest::from_bytes([141; 32]),
        }),
        removed_artifacts: 1,
        physical_cleanup_pending: false,
        reclaimed_files: 1,
        reclaimed_bytes: Some(20),
        cleanup_error: None,
        retired_components: Vec::new(),
    };
    registry.record_configuration_result(
        &lease,
        trim_snap.job,
        &serde_json::to_value(&trim_report)?,
    )?;
    registry.complete_job(
        &lease,
        trim_snap.job,
        JobOutcome::Succeeded { revision: None },
    )?;
    registry.catalog_record_policy_job(id, trim_snap.operation_id)?;
    drop(lease);

    let rule_id = trim_snap.policy.denies[0].rule_id;
    let unblock_request = next_policy_request(
        &registry,
        &trim_request,
        PolicyChange::Unblock { rule_id },
        142,
    )?;
    let (ns, epoch) = registry.saved_request_epoch()?;
    apply(&mut registry, &unblock_request)?;
    let failed_unblock_job = registry.catalog_policy_status(id)?.unwrap().job;
    assert!(
        registry
            .catalog_policy_status(id)?
            .unwrap()
            .policy
            .denies
            .is_empty()
    );
    for _ in 1..=3 {
        let mut lease = crate::service::ProjectLease::acquire(&registry.root, binding)?;
        registry.admit_worker(&mut lease)?;
        registry.claim_job_id(&lease, failed_unblock_job)?.unwrap();
        drop(lease);
        let mut next = crate::service::ProjectLease::acquire(&registry.root, binding)?;
        registry.admit_worker(&mut next)?;
        registry.recover_committed_jobs(
            &next,
            None,
            crate::service::registry::CommittedScan::Read(None),
        )?;
    }
    assert_eq!(registry.job(failed_unblock_job)?.state, JobState::Failed);
    assert!(
        registry
            .catalog_policy_status(id)?
            .unwrap()
            .application
            .is_none()
    );

    // Refresh resumes the failed Unblock policy change using the refresh request key.
    let refresh_key = RequestKey {
        namespace: ns,
        epoch,
        nonce: Incarnation::from_bytes([143; 16]),
    };
    let resumed = registry.enqueue(binding, trim_request.caller, &refresh_key, JobKind::Index)?;
    assert_eq!(resumed.kind, JobKind::Configure);
    assert_eq!(resumed.state, JobState::Pending);
    assert_eq!(resumed.attempts, 0);
    assert_ne!(resumed.id, failed_unblock_job);
    assert_eq!(registry.catalog_policy_status(id)?.unwrap().job, resumed.id);
    // Exact-key replay returns the same resumed job without error.
    let replayed = registry.enqueue(binding, trim_request.caller, &refresh_key, JobKind::Index)?;
    assert_eq!(replayed.id, resumed.id);

    // Complete the resumed Unblock job -> policy application is recorded -> ordinary refresh succeeds.
    let mut lease = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    registry.admit_worker(&mut lease)?;
    registry.claim_job_id(&lease, resumed.id)?.unwrap();
    let snap = registry.catalog_policy_status(id)?.unwrap();
    let unblock_report = SourcePolicyApplyReport {
        observed_unix_ms: 200,
        policy_digest: snap.policy.identity()?,
        operation_id: snap.operation_id,
        no_index: false,
        removal_publication: Some(RevisionToken {
            incarnation: Incarnation::from_bytes([144; 16]),
            generation: 2,
            revision: Sha256Digest::from_bytes([145; 32]),
        }),
        removed_artifacts: 0,
        physical_cleanup_pending: false,
        reclaimed_files: 0,
        reclaimed_bytes: Some(0),
        cleanup_error: None,
        retired_components: Vec::new(),
    };
    registry.record_configuration_result(
        &lease,
        resumed.id,
        &serde_json::to_value(&unblock_report)?,
    )?;
    registry.complete_job(&lease, resumed.id, JobOutcome::Succeeded { revision: None })?;
    registry.catalog_record_policy_job(id, snap.operation_id)?;
    assert!(
        registry
            .catalog_policy_status(id)?
            .unwrap()
            .application
            .is_some()
    );
    let normal_refresh = registry.enqueue(
        binding,
        trim_request.caller,
        &RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([146; 16]),
        },
        JobKind::Index,
    )?;
    assert_eq!(normal_refresh.kind, JobKind::Index);

    // Case 2: Failed Trim (exclusion still listed) -> Refresh (Reconcile) also resumes policy job.
    let (_temp2, mut registry2, trim2) = fixture()?;
    let id2 = index(&trim2);
    let binding2 = index_record(&registry2.connection, id2)?.backing.binding;
    apply(&mut registry2, &trim2)?;
    let failed_trim_job = registry2.catalog_policy_status(id2)?.unwrap().job;
    for _ in 1..=3 {
        let mut lease = crate::service::ProjectLease::acquire(&registry2.root, binding2)?;
        registry2.admit_worker(&mut lease)?;
        registry2.claim_job_id(&lease, failed_trim_job)?.unwrap();
        drop(lease);
        let mut next = crate::service::ProjectLease::acquire(&registry2.root, binding2)?;
        registry2.admit_worker(&mut next)?;
        registry2.recover_committed_jobs(
            &next,
            None,
            crate::service::registry::CommittedScan::Read(None),
        )?;
    }
    assert_eq!(registry2.job(failed_trim_job)?.state, JobState::Failed);
    let (ns2, epoch2) = registry2.saved_request_epoch()?;
    let resumed_trim = registry2.enqueue(
        binding2,
        trim2.caller,
        &RequestKey {
            namespace: ns2,
            epoch: epoch2,
            nonce: Incarnation::from_bytes([147; 16]),
        },
        JobKind::Reconcile,
    )?;
    assert_eq!(resumed_trim.kind, JobKind::Configure);
    assert_eq!(resumed_trim.state, JobState::Pending);
    assert_eq!(resumed_trim.attempts, 0);
    assert_ne!(resumed_trim.id, failed_trim_job);
    Ok(())
}

#[test]
fn b5_apply_source_policy_work_stalled_retries_across_cooperative_and_forced_stops_up_to_three_attempts()
-> Result<()> {
    use airk_core::service_progress::{JobRetry, WorkPhase, WorkProgress};
    let (_temp, mut registry, trim_request) = fixture()?;
    let id = index(&trim_request);
    let binding = index_record(&registry.connection, id)?.backing.binding;
    apply(&mut registry, &trim_request)?;
    let job_id = registry.catalog_policy_status(id)?.unwrap().job;

    let stalled_progress = |job: Sha256Digest, grant: u8, seq: u64| WorkProgress {
        job,
        grant: Incarnation::from_bytes([grant; 16]),
        sequence: seq,
        phase: WorkPhase::Retiring,
        activity: Some(airk_core::service_progress::WorkActivity::ApplyingExclusion),
        work: None,
        unit: None,
        can_stop: None,
        retry: None,
        paused: false,
        stalled: true,
        elapsed_ms: 601_000,
        phase_elapsed_ms: 601_000,
        phase_totals_ms: Default::default(),
        last_advance_age_ms: Some(601_000),
        unpaused_idle_ms: 601_000,
        discovered_files: None,
        captured_files: 0,
        extracted_files: 0,
        prepared_changes: 40,
        committed_changes: 0,
        publications: 0,
        verified_objects: 32,
        indexed_files: None,
        total_files: Some(40),
        completed_semantic_units: None,
        publication: None,
    };

    // Attempt 1: cooperative watchdog stop (`defer_job_failure` with `"work_stalled"`).
    let mut lease1 = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    registry.admit_worker(&mut lease1)?;
    let claimed1 = registry.claim_job_id(&lease1, job_id)?.unwrap();
    assert_eq!(claimed1.attempts, 1);
    assert_eq!(claimed1.retry, Some(JobRetry::Automatic));
    // A full disk still does not defer ApplySourcePolicy.
    assert!(
        !registry.defer_job_failure(
            &lease1,
            job_id,
            "filesystem_storage_full",
            &crate::service::registry::RecoveryCondition::Delay,
            1_000,
        )?,
        "B5: filesystem_storage_full must not defer ApplySourcePolicy"
    );
    // Cooperative work_stalled on attempt 1 MUST defer (keep same job pending).
    assert!(
        registry.defer_job_failure(
            &lease1,
            job_id,
            "work_stalled",
            &crate::service::registry::RecoveryCondition::Delay,
            1_000,
        )?,
        "B5: attempt 1 cooperative work_stalled on ApplySourcePolicy must defer"
    );
    let after1 = registry.job(job_id)?;
    assert_eq!(after1.state, JobState::Pending);
    assert_eq!(after1.attempts, 1);
    assert_eq!(after1.retry, Some(JobRetry::Automatic));
    // Exercise the real recovery scheduler so attempt 2 can claim the exact same job.
    let due = registry.waiting_recoveries(10_000_000_000)?;
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].job, job_id);
    registry.check_recovery(job_id, true, 100_000)?;
    drop(lease1);

    // Attempt 2: forced watchdog exit (`stalled=true` progress + worker crash + recover_committed_jobs).
    let mut lease2 = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    let gen2 = registry.admit_worker(&mut lease2)?;
    let claimed2 = registry.claim_job_id(&lease2, job_id)?.unwrap();
    assert_eq!(claimed2.attempts, 2);
    assert_eq!(claimed2.retry, Some(JobRetry::Automatic));
    let worker2 = airk_core::service::WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([151; 16]),
        project: binding,
        fencing_generation: gen2,
    };
    registry.observe_progress(worker2, &stalled_progress(job_id, 152, 1), 2_000)?;
    drop(lease2);

    let mut lease3 = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    registry.admit_worker(&mut lease3)?;
    registry.recover_committed_jobs(
        &lease3,
        None,
        crate::service::registry::CommittedScan::Read(None),
    )?;
    let after2 = registry.job(job_id)?;
    assert_eq!(
        after2.state,
        JobState::Pending,
        "B5: attempt 2 forced watchdog exit must share the 3-attempt limit and remain Pending"
    );
    assert_eq!(after2.attempts, 2);
    assert_eq!(
        after2.retry,
        Some(JobRetry::Automatic),
        "C5/Fable-5: waiting job after 2 stops still has attempt 3 left, so retry reports Automatic"
    );

    // Attempt 3: claim same job, cooperative work_stalled -> exhausted!
    for w in registry.waiting_recoveries(10_000_000_000)? {
        registry.check_recovery(w.job, true, 200_000)?;
    }
    let claimed3 = registry.claim_job_id(&lease3, job_id)?.unwrap();
    assert_eq!(claimed3.attempts, 3);
    assert_eq!(claimed3.retry, Some(JobRetry::None));
    assert!(
        !registry.defer_job_failure(
            &lease3,
            job_id,
            "work_stalled",
            &crate::service::registry::RecoveryCondition::Delay,
            3_000,
        )?,
        "B5: attempt 3 work_stalled must exhaust and refuse further deferral"
    );
    registry.complete_job(
        &lease3,
        job_id,
        JobOutcome::Failed {
            code: "work_stalled".into(),
        },
    )?;
    assert_eq!(registry.job(job_id)?.state, JobState::Failed);
    drop(lease3);

    // Refresh resets the recovery budget so the newly resumed policy job gets a fresh 3-attempt budget.
    let (ns, epoch) = registry.saved_request_epoch()?;
    let resumed = registry.enqueue(
        binding,
        trim_request.caller,
        &RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([155; 16]),
        },
        JobKind::Index,
    )?;
    assert_eq!(resumed.retry, Some(JobRetry::Automatic));

    // Other Configure jobs (non-ApplySourcePolicy, prepare=false) must STILL refuse work_stalled deferral.
    let other_temp = tempfile::tempdir()?;
    let other_control = other_temp.path().join("control");
    std::fs::create_dir(&other_control)?;
    let mut other_reg = ServiceRegistry::open(&other_control, Incarnation::from_bytes([156; 16]))?;
    let other_proj = ProjectRegistration::new(
        other_temp.path().join("src").to_str().unwrap().into(),
        other_temp.path().join("data").to_str().unwrap().into(),
        "other-cfg".into(),
    )?;
    other_reg.register(&other_proj)?;
    let (ons, oepoch) = other_reg.saved_request_epoch()?;
    let other_cfg = other_reg.enqueue_configuration(
        other_proj.binding,
        Incarnation::from_bytes([157; 16]),
        &RequestKey {
            namespace: ons,
            epoch: oepoch,
            nonce: Incarnation::from_bytes([158; 16]),
        },
        &ConfigurationRequest {
            prepare: false,
            incarnation: ons,
            settings: other_proj.binding,
            configuration: ProjectConfiguration::Unregister,
        },
        Sha256Digest::from_bytes([159; 32]),
    )?;
    let mut olease = crate::service::ProjectLease::acquire(&other_control, other_proj.binding)?;
    other_reg.admit_worker(&mut olease)?;
    other_reg.claim_job_id(&olease, other_cfg.id)?.unwrap();
    assert!(
        !other_reg.defer_job_failure(
            &olease,
            other_cfg.id,
            "work_stalled",
            &crate::service::registry::RecoveryCondition::Delay,
            1_000,
        )?,
        "B5: non-ApplySourcePolicy Configure job must NOT defer on work_stalled"
    );
    Ok(())
}

#[test]
fn c5_exclusion_attempts_are_independent_of_work_budget_console_limit_is_3_and_waiting_retry_is_automatic()
-> Result<()> {
    assert_exclusion_attempt_budget("work_stalled")?;
    assert_exclusion_attempt_budget("current_database_admission_busy")?;
    assert_exclusion_attempt_budget("source_unavailable")
}

fn assert_exclusion_attempt_budget(code: &str) -> Result<()> {
    use airk_core::service_progress::{JobRetry, WorkPhase, WorkProgress};
    let (_temp, mut registry, trim_request) = fixture()?;
    let id = index(&trim_request);
    let binding = index_record(&registry.connection, id)?.backing.binding;

    // 1. Pre-charge work:{project} to failures == 2 via two ordinary Index deferrals, then let it fail.
    let (ns0, epoch0) = registry.saved_request_epoch()?;
    let idx_job = registry.enqueue(
        binding,
        trim_request.caller,
        &RequestKey {
            namespace: ns0,
            epoch: epoch0,
            nonce: Incarnation::from_bytes([170; 16]),
        },
        JobKind::Index,
    )?;
    let mut lease = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    registry.admit_worker(&mut lease)?;
    for round in 1..=2u64 {
        registry.claim_job_id(&lease, idx_job.id)?.unwrap();
        assert!(registry.defer_job_failure(
            &lease,
            idx_job.id,
            "filesystem_storage_full",
            &crate::service::registry::RecoveryCondition::Delay,
            round * 1_000,
        )?);
        for w in registry.waiting_recoveries(10_000_000_000)? {
            registry.check_recovery(w.job, true, round * 100_000)?;
        }
    }
    registry.claim_job_id(&lease, idx_job.id)?.unwrap();
    // Third deferral of ordinary Index must fail because work:{project} already has 2 failures.
    assert!(!registry.defer_job_failure(
        &lease,
        idx_job.id,
        "filesystem_storage_full",
        &crate::service::registry::RecoveryCondition::Delay,
        3_000,
    )?);
    registry.complete_job(
        &lease,
        idx_job.id,
        JobOutcome::Failed {
            code: "filesystem_storage_full".into(),
        },
    )?;
    drop(lease);

    let work_failures = |reg: &ServiceRegistry| -> Result<u32> {
        Ok(reg.connection.query_row(
            "SELECT coalesce((SELECT failures FROM service_recovery_budget WHERE scope=?1),0)",
            [format!("work:{binding}")],
            |r| r.get(0),
        )?)
    };
    assert_eq!(work_failures(&registry)?, 2);

    // 2. Admit a brand-new exclusion policy job: starts at attempts=0 with retry=Automatic despite work:{project}==2!
    apply(&mut registry, &trim_request)?;
    let policy_job_id = registry.catalog_policy_status(id)?.unwrap().job;
    let initial = registry.job(policy_job_id)?;
    assert_eq!(initial.attempts, 0);
    assert_eq!(
        initial.retry,
        Some(JobRetry::Automatic),
        "C5: new policy job must report retry=Automatic regardless of prior Index work: budget"
    );

    // Attempt 1 defers without changing the shared folder budget.
    let mut lease1 = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    registry.admit_worker(&mut lease1)?;
    let a1 = registry.claim_job_id(&lease1, policy_job_id)?.unwrap();
    assert_eq!(a1.attempts, 1);
    assert_eq!(a1.retry, Some(JobRetry::Automatic));
    assert!(
        registry.defer_job_failure(
            &lease1,
            policy_job_id,
            code,
            &crate::service::registry::RecoveryCondition::Delay,
            10_000,
        )?,
        "C5: policy attempt 1 with {code} must defer despite the pre-charged folder budget"
    );
    assert_eq!(
        work_failures(&registry)?,
        2,
        "C5: policy retry for {code} must not charge the folder budget"
    );
    let obs1 = registry.recovery_observations(binding)?;
    let stall_obs1 = obs1
        .iter()
        .find(|o| o.job == Some(policy_job_id))
        .expect("policy recovery observation");
    assert_eq!(
        stall_obs1.limit, 3,
        "C5: console limit for {code} must be 3"
    );
    assert_eq!(stall_obs1.attempts, 1);
    let waiting_after1 = registry.job(policy_job_id)?;
    assert_eq!(waiting_after1.state, JobState::Pending);
    assert_eq!(waiting_after1.retry, Some(JobRetry::Automatic));
    for w in registry.waiting_recoveries(10_000_000_000)? {
        registry.check_recovery(w.job, true, 500_000)?;
    }
    drop(lease1);

    // Attempt 2: forced watchdog exit -> MUST stay Pending (attempt 3 still left), work:{project} STILL 2,
    // and waiting job MUST STILL report retry == Some(JobRetry::Automatic)!
    let mut lease2 = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    let gen2 = registry.admit_worker(&mut lease2)?;
    let a2 = registry.claim_job_id(&lease2, policy_job_id)?.unwrap();
    assert_eq!(a2.attempts, 2);
    assert_eq!(a2.retry, Some(JobRetry::Automatic));
    let worker2 = airk_core::service::WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([171; 16]),
        project: binding,
        fencing_generation: gen2,
    };
    registry.observe_progress(
        worker2,
        &WorkProgress {
            job: policy_job_id,
            grant: Incarnation::from_bytes([172; 16]),
            sequence: 1,
            phase: WorkPhase::Retiring,
            activity: Some(airk_core::service_progress::WorkActivity::ApplyingExclusion),
            work: None,
            unit: None,
            can_stop: None,
            retry: None,
            paused: false,
            stalled: true,
            elapsed_ms: 601_000,
            phase_elapsed_ms: 601_000,
            phase_totals_ms: Default::default(),
            last_advance_age_ms: Some(601_000),
            unpaused_idle_ms: 601_000,
            discovered_files: None,
            captured_files: 0,
            extracted_files: 0,
            prepared_changes: 40,
            committed_changes: 0,
            publications: 0,
            verified_objects: 32,
            indexed_files: None,
            total_files: Some(40),
            completed_semantic_units: None,
            publication: None,
        },
        20_000,
    )?;
    drop(lease2);

    let mut lease3 = crate::service::ProjectLease::acquire(&registry.root, binding)?;
    registry.admit_worker(&mut lease3)?;
    registry.recover_committed_jobs(
        &lease3,
        None,
        crate::service::registry::CommittedScan::Read(None),
    )?;
    assert_eq!(
        work_failures(&registry)?,
        2,
        "C5: forced policy stall must not charge work: budget"
    );
    let waiting_after2 = registry.job(policy_job_id)?;
    assert_eq!(waiting_after2.state, JobState::Pending);
    assert_eq!(waiting_after2.attempts, 2);
    assert_eq!(
        waiting_after2.retry,
        Some(JobRetry::Automatic),
        "C5/Fable-5: waiting job with 3rd attempt still left must report retry=Automatic"
    );

    // Attempt 3: running reports retry=None, console reports 3 of 3 (not 3 of 2), stall exhausts!
    for w in registry.waiting_recoveries(10_000_000_000)? {
        registry.check_recovery(w.job, true, 600_000)?;
    }
    let a3 = registry.claim_job_id(&lease3, policy_job_id)?.unwrap();
    assert_eq!(a3.attempts, 3);
    assert_eq!(a3.retry, Some(JobRetry::None));
    let obs3 = registry.recovery_observations(binding)?;
    let stall_obs3 = obs3
        .iter()
        .find(|o| o.job == Some(policy_job_id))
        .expect("attempt 3 observation");
    assert_eq!(
        (stall_obs3.attempts, stall_obs3.limit),
        (3, 3),
        "C5: attempt 3 must show 3 of 3, never 3 of 2"
    );
    assert!(
        !registry.defer_job_failure(
            &lease3,
            policy_job_id,
            code,
            &crate::service::registry::RecoveryCondition::Delay,
            30_000,
        )?,
        "C5: the third attempt with {code} must exhaust the policy job"
    );
    registry.complete_job(
        &lease3,
        policy_job_id,
        JobOutcome::Failed { code: code.into() },
    )?;
    drop(lease3);

    // 3. Refresh resumes the failed exclusion: new job starts at attempts=0 (retry=Automatic),
    //    AND work:{project} MUST STAY 2 (not cleared by policy resume!).
    let (ns1, epoch1) = registry.saved_request_epoch()?;
    let resumed = registry.enqueue(
        binding,
        trim_request.caller,
        &RequestKey {
            namespace: ns1,
            epoch: epoch1,
            nonce: Incarnation::from_bytes([173; 16]),
        },
        JobKind::Index,
    )?;
    assert_eq!(resumed.kind, JobKind::Configure);
    assert_eq!(resumed.attempts, 0);
    assert_eq!(resumed.retry, Some(JobRetry::Automatic));
    assert_eq!(
        work_failures(&registry)?,
        2,
        "C5: policy resume must NOT clear the project's work: budget"
    );
    Ok(())
}

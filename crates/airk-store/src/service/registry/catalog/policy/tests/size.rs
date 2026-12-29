// SPDX-License-Identifier: Apache-2.0
//! Folders that AIRK leaves out for their size: the refresh that belongs to the
//! change, and the marker that allows only one such change per failed scan.
use super::*;
use airk_core::{
    size_exclusions::{SizeExclusion, SizeLimit},
    source_policy::{DenyReason, SizeRule, TrimRule},
};

fn left_out(root: SourceRootId, path: &str, rule: u8) -> SizeRule {
    SizeRule {
        rule_id: DenyId::from_identity(Incarnation::from_bytes([rule; 16])),
        source_root_id: root,
        path: path.into(),
        size: SizeExclusion {
            limit: SizeLimit::Files,
            allowed: 10,
            measured: 14,
            source_bytes: 0,
            files: 8,
            extracted_bytes: None,
        },
    }
}

/// The first policy of the fixture index, as `change` makes it.
pub(super) fn first(
    registry: &ServiceRegistry,
    request: &CatalogRequest,
    change: PolicyChange,
) -> Result<CatalogRequest> {
    let mut request = request.clone();
    let id = index(&request);
    let policy = SourcePolicy::initial(
        &index_record(&registry.connection, id)?,
        source_roots(&registry.connection, id)?,
        &change,
    )?;
    let CatalogOperation::ChangeIndexPolicy {
        change: planned,
        configuration,
        ..
    } = &mut request.operation
    else {
        unreachable!()
    };
    *planned = change;
    let ProjectConfiguration::ApplySourcePolicy { policy: saved, .. } =
        &mut configuration.configuration
    else {
        unreachable!()
    };
    **saved = policy;
    request.validate()?;
    Ok(request)
}

pub(super) fn root_of(request: &CatalogRequest) -> SourceRootId {
    match &request.operation {
        CatalogOperation::ChangeIndexPolicy {
            change: PolicyChange::Trim { selector, .. },
            ..
        } => selector.source_root_id,
        _ => unreachable!(),
    }
}

/// Every job of the folder, oldest first.
fn jobs(registry: &ServiceRegistry) -> Result<Vec<(String, String)>> {
    let mut statement = registry
        .connection
        .prepare("SELECT kind,state FROM service_jobs ORDER BY seq")?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn pair(kind: &str, state: &str) -> (String, String) {
    (kind.into(), state.into())
}

/// Let the worker apply the current policy.
pub(super) fn applied(registry: &mut ServiceRegistry, id: IndexId, now: u64) -> Result<()> {
    let current = registry.catalog_policy_status(id)?.unwrap();
    let mut lease =
        crate::service::ProjectLease::acquire(&registry.root, current.policy.owner_binding)?;
    registry.admit_worker(&mut lease)?;
    registry.claim_job_id(&lease, current.job)?.unwrap();
    let report = SourcePolicyApplyReport {
        observed_unix_ms: now,
        policy_digest: current.policy.identity()?,
        operation_id: current.operation_id,
        no_index: true,
        removal_publication: None,
        removed_artifacts: 0,
        physical_cleanup_pending: false,
        reclaimed_files: 0,
        reclaimed_bytes: None,
        cleanup_error: None,
        retired_components: Vec::new(),
    };
    registry.record_configuration_result(&lease, current.job, &serde_json::to_value(&report)?)?;
    registry.complete_job(
        &lease,
        current.job,
        JobOutcome::Succeeded { revision: None },
    )?;
    registry.catalog_record_policy_job(id, current.operation_id)?;
    Ok(())
}

/// Run the next waiting scan and settle it with `outcome`.
fn scanned(
    registry: &mut ServiceRegistry,
    id: IndexId,
    outcome: JobOutcome,
    policy: Option<Sha256Digest>,
) -> Result<()> {
    scanned_beside(registry, id, outcome, false, policy)
}

/// The same scan, while another program holds one of the files or not.
fn scanned_beside(
    registry: &mut ServiceRegistry,
    id: IndexId,
    outcome: JobOutcome,
    in_use: bool,
    policy: Option<Sha256Digest>,
) -> Result<()> {
    let project = index_record(&registry.connection, id)?.backing.binding;
    let next = registry
        .next_pending_job(project)?
        .context("no scan waits")?;
    assert_eq!(next.kind, JobKind::Index);
    let mut lease = crate::service::ProjectLease::acquire(&registry.root, project)?;
    registry.admit_worker(&mut lease)?;
    registry.claim_job_id(&lease, next.id)?.unwrap();
    registry.complete_scan_at(&lease, next.id, outcome, 1_000, in_use, None, policy)?;
    Ok(())
}

/// A scan that left a file in use has still seen the whole index. It ends the
/// marker, and only the short wait for that file follows. The same holds if the
/// worker is gone after the scan was stored and the next one settles its job.
#[test]
fn a_complete_scan_with_a_file_in_use_ends_the_marker_and_the_long_wait() -> Result<()> {
    use super::super::super::super::recovery::SourceBackoffKind;
    use crate::service::{ProjectLease, registry::CommittedScan};
    for settled_after_a_crash in [false, true] {
        let (_temp, mut registry, original) = fixture()?;
        let (id, root) = (index(&original), root_of(&original));
        let project = index_record(&registry.connection, id)?.backing.binding;
        super::super::super::super::watch::ensure_row(&registry.connection, project)?;
        failed_for_size(&registry, project, 500)?;
        let change = PolicyChange::LeaveOutForSize {
            rules: vec![left_out(root, "big", 20)],
            generated_files: None,
        };
        let request = first(&registry, &original, change)?;
        apply(&mut registry, &request)?;
        applied(&mut registry, id, 600)?;
        let policy = registry.catalog_policy_status(id)?.unwrap().policy;
        let digest = policy.identity()?;
        let ended = if settled_after_a_crash {
            let job = registry.next_pending_job(project)?.context("no scan")?;
            let mut gone = ProjectLease::acquire(&registry.root, project)?;
            registry.admit_worker(&mut gone)?;
            registry.claim_job_id(&gone, job.id)?.unwrap();
            drop(gone);
            let mut next = ProjectLease::acquire(&registry.root, project)?;
            registry.admit_worker(&mut next)?;
            let mut scan = finished(job.id, Some(digest));
            scan.check.in_use_files = 1;
            registry.recover_committed_jobs(&next, None, CommittedScan::Read(Some(&scan)))?;
            assert_eq!(registry.job(job.id)?.state, JobState::Succeeded);
            scan.check.completed_unix_ms
        } else {
            let done = JobOutcome::Succeeded { revision: None };
            scanned_beside(&mut registry, id, done, true, Some(digest))?;
            1_000
        };
        let status = registry.catalog_policy_status(id)?.unwrap();
        assert!(!status.size_adjustment_open);
        let (wait, next) = registry.source_backoff(project)?.context("no wait")?;
        assert_eq!((wait.kind, wait.step), (SourceBackoffKind::InUse, 1));
        assert_eq!(next, ended + 15_000);
    }
    Ok(())
}

/// The long wait belongs to the size failure alone. What the scan after an
/// exclusion of the user finds starts with its own first interval. So does what
/// follows a size failure without an exclusion. A file in use and another
/// failure still share their step.
#[test]
fn what_follows_a_failure_for_size_starts_with_its_own_first_interval() -> Result<()> {
    use super::super::super::super::recovery::{
        SourceBackoffKind::{Failure, InUse},
        advance_source_backoff,
    };
    for excluded in [true, false] {
        for (kind, first_wait, other, second_wait) in [
            (InUse, 15_000, Failure, 20_000),
            (Failure, 10_000, InUse, 30_000),
        ] {
            let (_temp, mut registry, original) = fixture()?;
            let id = index(&original);
            let project = index_record(&registry.connection, id)?.backing.binding;
            super::super::super::super::watch::ensure_row(&registry.connection, project)?;
            failed_for_size(&registry, project, 1_000)?;
            if excluded {
                apply(&mut registry, &original)?;
                applied(&mut registry, id, 1_500)?;
            }
            let next = advance_source_backoff(&registry.connection, project, kind, 5_000, false)?;
            assert_eq!(next, 5_000 + first_wait, "{kind:?} {excluded}");
            let (wait, _) = registry.source_backoff(project)?.context("no wait")?;
            assert_eq!((wait.kind, wait.step), (kind, 1));
            let next = advance_source_backoff(&registry.connection, project, other, 50_000, false)?;
            assert_eq!(next, 50_000 + second_wait, "{other:?} {excluded}");
        }
    }
    Ok(())
}

/// The step of a file in use does not survive an exclusion by the user either.
#[test]
fn an_exclusion_by_the_user_starts_the_steps_again() -> Result<()> {
    use super::super::super::super::recovery::{SourceBackoffKind::InUse, advance_source_backoff};
    let (_temp, mut registry, original) = fixture()?;
    let id = index(&original);
    let project = index_record(&registry.connection, id)?.backing.binding;
    super::super::super::super::watch::ensure_row(&registry.connection, project)?;
    for now in [1_000, 2_000, 3_000] {
        advance_source_backoff(&registry.connection, project, InUse, now, false)?;
    }
    apply(&mut registry, &original)?;
    applied(&mut registry, id, 3_500)?;
    let next = advance_source_backoff(&registry.connection, project, InUse, 4_000, false)?;
    assert_eq!(next, 4_000 + 15_000);
    Ok(())
}

/// What a scan that failed for size at `now` leaves behind.
fn failed_for_size(registry: &ServiceRegistry, project: ProjectBinding, now: u64) -> Result<()> {
    use super::super::super::super::recovery::{SourceBackoffKind, advance_source_backoff};
    let next = advance_source_backoff(
        &registry.connection,
        project,
        SourceBackoffKind::SizeLimit,
        now,
        false,
    )?;
    registry.connection.execute(
        "INSERT INTO service_recovery_budget VALUES('source:'||?1,'source_file_limit_exceeded',3,?2,?3,0)",
        params![project.to_string(), i64::try_from(next)?, i64::try_from(now)?],
    )?;
    Ok(())
}

/// A user excludes a folder after a failure for size. The next automatic scan
/// follows the exclusion. It does not wait for the hour or the day that belongs
/// to the failure.
#[test]
fn an_exclusion_by_the_user_ends_the_wait_after_a_failure_for_size() -> Result<()> {
    use super::super::super::super::watch::{automatic_source_candidate, ensure_row};
    let (_temp, mut registry, original) = fixture()?;
    let id = index(&original);
    let project = index_record(&registry.connection, id)?.backing.binding;
    ensure_row(&registry.connection, project)?;
    registry
        .connection
        .execute("UPDATE service_watch SET enabled=1,requested=5", [])?;
    failed_for_size(&registry, project, 1_000)?;
    assert_eq!(
        automatic_source_candidate(&registry.connection, project, 2_000, None)?,
        None
    );

    apply(&mut registry, &original)?;
    assert_eq!(jobs(&registry)?, [pair("configure", "pending")]);
    assert_eq!(
        automatic_source_candidate(&registry.connection, project, 2_000, None)?,
        None,
        "the scan waits until the exclusion is applied"
    );
    applied(&mut registry, id, 1_500)?;
    assert_eq!(
        automatic_source_candidate(&registry.connection, project, 2_000, None)?,
        Some(5)
    );

    Ok(())
}

/// The user canceled the retry before the exclusion. It stays canceled.
#[test]
fn an_exclusion_by_the_user_does_not_bring_back_a_canceled_retry() -> Result<()> {
    use super::super::super::super::watch::{automatic_source_candidate, ensure_row};
    let (_temp, mut registry, original) = fixture()?;
    let id = index(&original);
    let project = index_record(&registry.connection, id)?.backing.binding;
    ensure_row(&registry.connection, project)?;
    registry.connection.execute(
        "UPDATE service_watch SET enabled=1,requested=5,blocked_revision=5",
        [],
    )?;
    failed_for_size(&registry, project, 1_000)?;
    apply(&mut registry, &original)?;
    applied(&mut registry, id, 1_500)?;
    assert_eq!(
        automatic_source_candidate(&registry.connection, project, 2_000, None)?,
        None
    );
    // The wait itself is over: a change after the cancellation starts a scan.
    registry
        .connection
        .execute("UPDATE service_watch SET requested=6", [])?;
    assert_eq!(
        automatic_source_candidate(&registry.connection, project, 2_000, None)?,
        Some(6)
    );
    Ok(())
}

/// The exclusion, its removal job and its refresh are stored together. The
/// refresh waits for the exclusion, and what the failed scan left behind does
/// not delay it.
#[test]
fn leaving_folders_out_brings_its_own_refresh() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let (id, root) = (index(&original), root_of(&original));
    let project = index_record(&registry.connection, id)?.backing.binding;
    super::super::super::super::watch::ensure_row(&registry.connection, project)?;
    registry.connection.execute(
        "UPDATE service_watch SET enabled=1,requested=5,attempts=3,next_ms=9000000000000,blocked_revision=5",
        [],
    )?;
    failed_for_size(&registry, project, 1_000)?;
    let change = PolicyChange::LeaveOutForSize {
        rules: vec![left_out(root, "big", 20), left_out(root, "large", 21)],
        generated_files: None,
    };
    let request = first(&registry, &original, change)?;
    let review = registry.catalog_preview(&request)?;
    let impact = review.source_policy_impact.as_ref().unwrap();
    assert_eq!(impact.target.path, "big");
    assert_eq!(impact.other_targets.len(), 1);
    assert_eq!(impact.other_targets[0].path, "large");
    assert!(jobs(&registry)?.is_empty(), "a review queues nothing");
    apply(&mut registry, &request)?;

    let current = registry.catalog_policy_status(id)?.unwrap();
    assert!(current.size_adjustment_open);
    assert_eq!(current.policy.denies.len(), 2);
    assert_eq!(
        jobs(&registry)?,
        [pair("configure", "pending"), pair("index", "pending")]
    );
    assert_eq!(
        registry.next_pending_job(project)?.unwrap().id,
        current.job,
        "the refresh waits until the folders are left out"
    );
    let (attempts, next_ms, blocked, budgets): (i64, i64, Option<i64>, i64) =
        registry.connection.query_row(
            "SELECT attempts,next_ms,blocked_revision,(SELECT count(*) FROM service_recovery_budget) FROM service_watch",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    assert_eq!((attempts, next_ms, blocked, budgets), (0, 0, None, 0));
    applied(&mut registry, id, 100)?;
    let digest = current.policy.identity()?;
    scanned(
        &mut registry,
        id,
        JobOutcome::Succeeded { revision: None },
        Some(digest),
    )?;
    let indexed: i64 =
        registry
            .connection
            .query_row("SELECT indexed FROM service_watch", [], |row| row.get(0))?;
    assert_eq!(indexed, 5, "the refresh covers every change so far");
    Ok(())
}

/// The marker allows one change per failed scan. Only a completed scan of the
/// whole index with the present exclusions ends it, or a change of the user.
#[test]
fn a_second_size_change_needs_a_completed_scan_or_a_change_of_the_user() -> Result<()> {
    let open = |registry: &ServiceRegistry, id| -> Result<bool> {
        Ok(registry
            .catalog_policy_status(id)?
            .unwrap()
            .size_adjustment_open)
    };
    let (_temp, mut registry, original) = fixture()?;
    let (id, root) = (index(&original), root_of(&original));
    let leave = |path: &str, rule| PolicyChange::LeaveOutForSize {
        rules: vec![left_out(root, path, rule)],
        generated_files: None,
    };
    let request = first(&registry, &original, leave("big", 20))?;
    apply(&mut registry, &request)?;
    applied(&mut registry, id, 100)?;
    let digest = registry
        .catalog_policy_status(id)?
        .unwrap()
        .policy
        .identity()?;
    let failed = JobOutcome::Failed {
        code: "source_file_limit_exceeded".into(),
    };
    scanned(&mut registry, id, failed, Some(digest))?;
    assert!(open(&registry, id)?, "a failed scan keeps the marker");

    let second = next_policy_request(&registry, &request, leave("large", 21), 60)?;
    let refused = registry.catalog_preview(&second).unwrap_err();
    assert!(
        refused.to_string().contains("already left folders out"),
        "{refused}"
    );

    // A scan with other exclusions, or one that does not name them, says nothing
    // about the present ones.
    for scanned_with in [None, Some(Sha256Digest::from_bytes([77; 32]))] {
        let project = index_record(&registry.connection, id)?.backing.binding;
        let nonce = Incarnation::from_bytes([61 + scanned_with.is_some() as u8; 16]);
        registry.enqueue_internal(project, original.caller, JobKind::Index, nonce)?;
        let done = JobOutcome::Succeeded { revision: None };
        scanned(&mut registry, id, done, scanned_with)?;
        assert!(open(&registry, id)?);
    }
    let project = index_record(&registry.connection, id)?.backing.binding;
    let nonce = Incarnation::from_bytes([63; 16]);
    registry.enqueue_internal(project, original.caller, JobKind::Index, nonce)?;
    let done = JobOutcome::Succeeded { revision: None };
    scanned(&mut registry, id, done, Some(digest))?;
    assert!(!open(&registry, id)?);
    let after = registry.catalog_policy_status(id)?.unwrap();
    assert_eq!(
        after.policy.identity()?,
        digest,
        "the exclusions stay as they are"
    );
    assert!(after.application.is_some());

    // Now AIRK may leave out another folder. A change of the user ends that too.
    let second = next_policy_request(&registry, &request, leave("large", 21), 64)?;
    apply(&mut registry, &second)?;
    applied(&mut registry, id, 200)?;
    let digest = registry
        .catalog_policy_status(id)?
        .unwrap()
        .policy
        .identity()?;
    scanned(&mut registry, id, JobOutcome::Canceled, Some(digest))?;
    assert!(open(&registry, id)?, "a canceled scan keeps the marker");
    let other = PolicyChange::Trim {
        rule_id: DenyId::from_identity(Incarnation::from_bytes([22; 16])),
        selector: ScopeAtom {
            source_root_id: root,
            kind: PathScope::Exact,
            path: "private.rs".into(),
        },
    };
    let by_user = next_policy_request(&registry, &request, other, 65)?;
    apply(&mut registry, &by_user)?;
    assert!(!open(&registry, id)?);
    Ok(())
}

/// What the index stored about the scan of `job`, which used `source_policy`.
fn finished(
    job: Sha256Digest,
    source_policy: Option<Sha256Digest>,
) -> crate::current::plain::FinishedScan {
    use airk_core::index_freshness::{RECONCILIATION_VERSION, Reconciliation, RefreshAttempt};
    crate::current::plain::FinishedScan {
        check: Reconciliation {
            version: RECONCILIATION_VERSION,
            publication: airk_core::identity::RevisionToken {
                incarnation: Incarnation::from_bytes([90; 16]),
                generation: 4,
                revision: Sha256Digest::from_bytes([91; 32]),
            },
            sources: Sha256Digest::from_bytes([92; 32]),
            roots: None,
            watch: None,
            refresh: Some(RefreshAttempt {
                job_id: job,
                attempt: 1,
            }),
            started_unix_ms: 100,
            completed_unix_ms: 200,
            in_use_files: 0,
        },
        source_policy,
    }
}

/// A worker is gone after the index stored its scan and before the registry
/// settled the job. The next worker's recovery ends the marker only if it settles
/// that job, and only for a scan with the present exclusions.
#[test]
fn a_scan_settled_after_a_crash_ends_the_marker_like_any_other() -> Result<()> {
    use crate::service::{collection::RebuildReceipt, registry::CommittedScan};
    for kind in [JobKind::Index, JobKind::Reconcile, JobKind::Rebuild] {
        for (used, ends) in [("present", true), ("others", false), ("unknown", false)] {
            let (_temp, mut registry, original) = fixture()?;
            let (id, root) = (index(&original), root_of(&original));
            let leave = PolicyChange::LeaveOutForSize {
                rules: vec![left_out(root, "big", 20)],
                generated_files: None,
            };
            let request = first(&registry, &original, leave)?;
            apply(&mut registry, &request)?;
            applied(&mut registry, id, 100)?;
            let project = index_record(&registry.connection, id)?.backing.binding;
            let present = registry.catalog_policy_status(id)?.unwrap().policy;
            let scanned = match used {
                "present" => Some(present.identity()?),
                "others" => Some(Sha256Digest::from_bytes([77; 32])),
                _ => None,
            };
            if kind != JobKind::Index {
                registry.connection.execute(
                    "UPDATE service_jobs SET state='canceled',outcome=?1 WHERE kind='index'",
                    [serde_json::to_vec(&JobOutcome::Canceled)?],
                )?;
                let nonce = Incarnation::from_bytes([66; 16]);
                registry.enqueue_internal(project, original.caller, kind, nonce)?;
            }
            let job = registry.next_pending_job(project)?.context("no scan")?;
            assert_eq!(job.kind, kind);
            let owner = |registry: &mut ServiceRegistry| -> Result<_> {
                let mut lease = crate::service::ProjectLease::acquire(&registry.root, project)?;
                registry.admit_worker(&mut lease)?;
                Ok(lease)
            };
            let open = |registry: &ServiceRegistry| -> Result<bool> {
                let status = registry.catalog_policy_status(id)?.unwrap();
                Ok(status.size_adjustment_open)
            };
            let lease = owner(&mut registry)?;
            registry.claim_job_id(&lease, job.id)?.unwrap();
            let scan = finished(job.id, scanned);
            let publication = scan.check.publication;
            let receipt = (kind == JobKind::Rebuild).then_some(RebuildReceipt {
                job: job.id,
                token: crate::current::CurrentToken {
                    incarnation: publication.incarnation,
                    sequence: publication.generation,
                    digest: publication.revision,
                },
            });
            // The worker that runs the job settles it itself.
            let read = || CommittedScan::Read(Some(&scan));
            registry.recover_committed_jobs(&lease, receipt.as_ref(), read())?;
            assert_eq!(registry.job(job.id)?.state, JobState::Running);
            assert!(open(&registry)?);
            drop(lease);

            let lease = owner(&mut registry)?;
            assert!(registry.interrupted_scan(&lease, receipt.as_ref())?);
            registry.recover_committed_jobs(&lease, receipt.as_ref(), read())?;
            assert_eq!(registry.job(job.id)?.state, JobState::Succeeded);
            assert_eq!(open(&registry)?, !ends, "{kind:?} {used}");
            assert_eq!(registry.catalog_policy_status(id)?.unwrap().policy, present);
            drop(lease);

            // A later adjustment is not ended by the scan before it: a second
            // recovery settles nothing.
            let mut again = registry.catalog_policy_status(id)?.unwrap();
            again.size_adjustment_open = true;
            write_snapshot(&registry.connection, &again)?;
            let lease = owner(&mut registry)?;
            assert!(!registry.interrupted_scan(&lease, receipt.as_ref())?);
            registry.recover_committed_jobs(&lease, receipt.as_ref(), read())?;
            assert!(open(&registry)?);
        }
    }
    Ok(())
}

/// A finished scan of another publication is not the scan of this rebuild.
#[test]
fn a_rebuild_borrows_no_scan_of_another_publication() -> Result<()> {
    use crate::service::{collection::RebuildReceipt, registry::CommittedScan};
    let (_temp, mut registry, original) = fixture()?;
    let (id, root) = (index(&original), root_of(&original));
    let leave = PolicyChange::LeaveOutForSize {
        rules: vec![left_out(root, "big", 20)],
        generated_files: None,
    };
    let request = first(&registry, &original, leave)?;
    apply(&mut registry, &request)?;
    applied(&mut registry, id, 100)?;
    let project = index_record(&registry.connection, id)?.backing.binding;
    registry.connection.execute(
        "UPDATE service_jobs SET state='canceled',outcome=?1 WHERE kind='index'",
        [serde_json::to_vec(&JobOutcome::Canceled)?],
    )?;
    let nonce = Incarnation::from_bytes([66; 16]);
    registry.enqueue_internal(project, original.caller, JobKind::Rebuild, nonce)?;
    let job = registry.next_pending_job(project)?.context("no rebuild")?;
    let present = registry.catalog_policy_status(id)?.unwrap().policy;
    let mut lease = crate::service::ProjectLease::acquire(&registry.root, project)?;
    registry.admit_worker(&mut lease)?;
    registry.claim_job_id(&lease, job.id)?.unwrap();
    drop(lease);
    let mut lease = crate::service::ProjectLease::acquire(&registry.root, project)?;
    registry.admit_worker(&mut lease)?;
    let scan = finished(job.id, Some(present.identity()?));
    let receipt = RebuildReceipt {
        job: job.id,
        token: crate::current::CurrentToken {
            incarnation: scan.check.publication.incarnation,
            sequence: scan.check.publication.generation + 1,
            digest: scan.check.publication.revision,
        },
    };
    registry.recover_committed_jobs(&lease, Some(&receipt), CommittedScan::Read(Some(&scan)))?;
    assert_eq!(registry.job(job.id)?.state, JobState::Succeeded);
    let status = registry.catalog_policy_status(id)?.unwrap();
    assert!(status.size_adjustment_open);
    Ok(())
}

/// One step takes the automatic exclusion back, leaves out what the user chose
/// and refreshes.
#[test]
fn a_replacement_and_its_refresh_are_one_step() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let (id, root) = (index(&original), root_of(&original));
    let rule = left_out(root, "big", 20);
    let change = PolicyChange::LeaveOutForSize {
        rules: vec![rule.clone()],
        generated_files: None,
    };
    let request = first(&registry, &original, change)?;
    apply(&mut registry, &request)?;
    applied(&mut registry, id, 100)?;
    let digest = registry
        .catalog_policy_status(id)?
        .unwrap()
        .policy
        .identity()?;
    scanned(
        &mut registry,
        id,
        JobOutcome::Succeeded { revision: None },
        Some(digest),
    )?;

    let deeper = TrimRule {
        rule_id: DenyId::from_identity(Incarnation::from_bytes([23; 16])),
        selector: ScopeAtom {
            source_root_id: root,
            kind: PathScope::Subtree,
            path: "big/raw".into(),
        },
    };
    let change = PolicyChange::ReplaceSizeExclusions {
        removed: vec![rule.rule_id],
        added: vec![deeper.clone()],
    };
    let replace = next_policy_request(&registry, &request, change, 66)?;
    let review = registry.catalog_preview(&replace)?;
    let impact = review.source_policy_impact.as_ref().unwrap();
    assert_eq!(impact.target.path, "big/raw");
    assert_eq!(impact.other_targets[0].path, "big");
    apply(&mut registry, &replace)?;
    let current = registry.catalog_policy_status(id)?.unwrap();
    assert_eq!(current.policy.denies.len(), 1);
    assert_eq!(current.policy.denies[0].path, "big/raw");
    assert_eq!(current.policy.denies[0].reason, DenyReason::Trim);
    assert!(!current.size_adjustment_open);
    assert_eq!(
        jobs(&registry)?[2..],
        [pair("configure", "pending"), pair("index", "pending")]
    );
    Ok(())
}

/// When the exclusion cannot be applied, its own waiting refresh does not stand
/// in the way of a retry or of taking the exclusion back. Other work does.
#[test]
fn the_waiting_refresh_does_not_block_a_retry_or_an_unblock() -> Result<()> {
    for other_work in [false, true] {
        let (_temp, mut registry, original) = fixture()?;
        let (id, root) = (index(&original), root_of(&original));
        let rule = left_out(root, "big", 20);
        let change = PolicyChange::LeaveOutForSize {
            rules: vec![rule.clone()],
            generated_files: None,
        };
        let request = first(&registry, &original, change)?;
        apply(&mut registry, &request)?;
        let current = registry.catalog_policy_status(id)?.unwrap();
        registry.connection.execute(
            "UPDATE service_jobs SET state='failed',outcome=?1 WHERE id=?2",
            params![
                serde_json::to_vec(&JobOutcome::Failed {
                    code: "fixture_interrupted".into()
                })?,
                current.job.to_string()
            ],
        )?;
        if other_work {
            registry.connection.execute("INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,'reconcile','pending',0,0)",params![Sha256Digest::from_bytes([30;32]).to_string(),current.policy.owner_binding.to_string()])?;
        }
        let change = PolicyChange::Unblock {
            rule_id: rule.rule_id,
        };
        let unblock = next_policy_request(&registry, &request, change, 67)?;
        let key = RequestKey {
            nonce: Incarnation::from_bytes([68; 16]),
            ..original.key.clone()
        };
        let review = registry.catalog_preview(&unblock);
        let retry =
            registry.catalog_resume_policy_job(id, current.operation_id, original.caller, &key);
        if other_work {
            for refused in [review.unwrap_err(), retry.unwrap_err()] {
                assert!(
                    refused.is::<airk_core::catalog_source_change::SourceChangeBusy>(),
                    "{refused:?}"
                );
            }
        } else {
            review?;
            assert_ne!(retry?.job, current.job);
            applied(&mut registry, id, 100)?;
            let digest = current.policy.identity()?;
            let done = JobOutcome::Succeeded { revision: None };
            scanned(&mut registry, id, done, Some(digest))?;
        }
    }
    Ok(())
}

/// The receipt of a change that names many folders is longer than the receipt of
/// any other change to one index. Everything that reads all receipts still works,
/// also for another index.
#[test]
fn a_receipt_with_many_folders_is_still_read() -> Result<()> {
    let (_temp, mut registry, original) = fixture()?;
    let (id, root) = (index(&original), root_of(&original));
    let rules = (0..40)
        .map(|number| left_out(root, &format!("measured/run-{number:02}"), 20 + number))
        .collect();
    let request = first(
        &registry,
        &original,
        PolicyChange::LeaveOutForSize {
            rules,
            generated_files: None,
        },
    )?;
    apply(&mut registry, &request)?;
    let length: i64 = registry.connection.query_row(
        "SELECT max(length(payload)) FROM index_operation_receipts",
        [],
        |row| row.get(0),
    )?;
    assert!(length > 16 * 1024, "{length}");
    let job = registry.catalog_policy_status(id)?.context("status")?.job;
    assert!(super::super::require_claim(&registry.connection, job)?);

    let tx = registry.connection.unchecked_transaction()?;
    super::super::super::record_pruning::prune_receipts(&tx, 0)?;
    tx.commit()?;

    // This index has no pending change of its source folders, so nothing is
    // found. A receipt over its bound would be the reason instead.
    let import = |state: &str| {
        registry.connection.execute(
            "UPDATE index_definitions SET source_import_state=?1",
            [state],
        )
    };
    import("pending_metadata")?;
    let refused = registry.catalog_pending_source_change(id).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "pending source metadata has no canonical begin or native setup receipt"
    );
    import("complete")?;

    let definition = index_record(&registry.connection, id)?;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let retire = CatalogRequest {
        caller: request.caller,
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([69; 16]),
        },
        expected_catalog_revision: super::super::super::state(&registry.connection)?.revision,
        operation: CatalogOperation::RetireIndex {
            id,
            expected_definition_revision: definition.definition_revision,
            expected_source_revision: definition.source_revision,
            reason: airk_core::catalog_source_change::IndexRetirementReason::Explicit,
        },
    };
    apply(&mut registry, &retire)?;
    assert!(registry.catalog_index_retirement_evidence(id)?.is_some());
    Ok(())
}

/// A receipt over the bound of every receipt was not written by AIRK. Pruning
/// refuses it like the other readers, also for a kind that it never prunes.
#[test]
fn pruning_refuses_a_receipt_over_the_bound() -> Result<()> {
    let (_temp, registry, _) = fixture()?;
    let prune = |bytes: i64| -> Result<usize> {
        let tx = registry.connection.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO index_operation_receipts VALUES(?1,'fixture','saved',1,zeroblob(?2))",
            rusqlite::params![Incarnation::from_bytes([99; 16]).to_string(), bytes],
        )?;
        super::super::super::record_pruning::prune_receipts(&tx, 0)
    };
    registry
        .connection
        .pragma_update(None, "ignore_check_constraints", true)?;
    assert_eq!(prune(57_344)?, 0);
    let refused = prune(57_345).unwrap_err().to_string();
    assert_eq!(refused, "catalog receipt exceeds bound");
    Ok(())
}

/// What a review names as changed: everything where the rule for generated files
/// is turned on or off, and otherwise the changed places with the size exclusions
/// that a kept folder takes back.
#[test]
fn a_choice_about_generated_files_names_what_it_can_change() -> Result<()> {
    use airk_core::generated_files::{GeneratedFilesChoices, KeptClass, KeptFolder, KeptFolders};
    let (_temp, mut registry, original) = fixture()?;
    let (id, root) = (index(&original), root_of(&original));
    let tree = |path: &str| ScopeAtom {
        source_root_id: root,
        kind: PathScope::Subtree,
        path: path.into(),
    };
    let choose = |on, kept| PolicyChange::ChooseGeneratedFiles {
        choices: GeneratedFilesChoices { rule: 1, on, kept },
    };
    let logs = KeptFolders::Folder(KeptFolder {
        root,
        path: "runs/one/log".into(),
    });
    let class = KeptFolders::Class(KeptClass {
        root,
        parent: "jobs".into(),
        name: "out".into(),
    });
    let named = |registry: &ServiceRegistry, change: &PolicyChange| {
        targets(&registry.connection, id, change)
    };
    assert_eq!(named(&registry, &choose(true, vec![]))?, [tree("")]);
    let (_other_temp, mut other, trim) = fixture()?;
    apply(&mut other, &trim)?;
    assert_eq!(
        named(&other, &choose(true, vec![logs.clone()]))?,
        [tree("")],
        "exclusions alone say nothing about generated files"
    );

    let oversized = PolicyChange::LeaveOutForSize {
        rules: vec![left_out(root, "runs/one", 21), left_out(root, "big", 22)],
        generated_files: Some(GeneratedFilesChoices::turned_on()),
    };
    assert_eq!(
        named(&registry, &oversized)?,
        [tree("runs/one"), tree("big"), tree("")]
    );
    let request = first(&registry, &original, oversized)?;
    apply(&mut registry, &request)?;
    assert_eq!(
        named(&registry, &choose(true, vec![logs.clone(), class.clone()]))?,
        [tree("runs/one/log"), tree("jobs"), tree("runs/one")]
    );
    assert_eq!(named(&registry, &choose(false, vec![]))?, [tree("")]);
    applied(&mut registry, id, 1_000)?;
    let digest = index_record(&registry.connection, id)?
        .policy
        .map(|policy| policy.digest);
    let done = JobOutcome::Succeeded { revision: None };
    scanned(&mut registry, id, done, digest)?;
    let keep = choose(true, vec![logs, class.clone()]);
    let request = next_policy_request(&registry, &request, keep, 31)?;
    apply(&mut registry, &request)?;
    assert_eq!(
        named(&registry, &choose(true, vec![class]))?,
        [tree("runs/one/log")]
    );
    let policy = registry.catalog_source_policy(id)?.context("a policy")?;
    let paths = policy.denies.iter().map(|rule| &*rule.path);
    assert_eq!(paths.collect::<Vec<_>>(), ["big"]);
    let after = jobs(&registry)?;
    let refresh = pair("index", "pending");
    assert_eq!(after.last(), Some(&refresh), "it brings its own refresh");
    Ok(())
}

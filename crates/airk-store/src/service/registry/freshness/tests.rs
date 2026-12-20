// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service::ProjectLease;
use airk_core::{
    identity::Incarnation,
    service::{JobKind, ProjectRegistration, WorkerIdentity},
    service_progress::{WorkPhase, WorkProgress},
    service_watch::WatchMark,
};
use anyhow::Context;

fn nonce(value: u8) -> Incarnation {
    Incarnation::from_bytes([value; 16])
}

fn folder(name: &str) -> Result<ProjectRegistration> {
    ProjectRegistration::new(format!("/{name}"), format!("/derived/{name}"), name.into())
}

/// A watcher report for the folder's current configuration.
fn unbroken(registry: &ServiceRegistry, project: ProjectBinding) -> Result<WatchReading> {
    Ok(WatchReading {
        report: 1,
        mark: WatchMark {
            watcher: nonce(5),
            configuration_epoch: registry.watch(project)?.configuration_epoch,
            gap_epoch: Some(10),
            changes: 20,
        },
        pending: false,
        roots: Some(Sha256Digest::from_bytes([6; 32])),
        closed: Some(Sha256Digest::from_bytes([7; 32])),
    })
}

/// What is left of a report that an unproven watch sent.
fn without_epoch(mut reading: WatchReading) -> WatchReading {
    reading.mark.gap_epoch = None;
    reading.roots = None;
    reading.closed = None;
    reading
}

/// Watching on, every root recorded as watched natively.
fn watch_natively(registry: &mut ServiceRegistry, project: ProjectBinding) -> Result<u64> {
    registry.configure_watch(project, true)?;
    let epoch = registry.watch(project)?.configuration_epoch;
    registry.record_watch_observation(project, epoch, 1, WatchBackend::Native, None, 1)?;
    Ok(epoch)
}

#[test]
fn only_a_running_unpaused_job_is_active() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let registration = folder("one")?;
    registry.register(&registration)?;
    let project = registration.binding;
    let idle = registry.source_freshness(project, 100, None)?;
    assert_eq!(
        idle,
        SourceObservation {
            observed_unix_ms: 100,
            watch: WatchEvidence::Off,
            configuration_epoch: registry.watch(project)?.configuration_epoch,
            reading: None,
            pending: false,
            paused: false,
            active: None,
            attempt: None,
        }
    );

    let mut lease = ProjectLease::acquire(directory.path(), project)?;
    let epoch = registry.admit_worker(&mut lease)?;
    let job = registry.enqueue_internal(project, nonce(1), JobKind::Index, nonce(2))?;
    let queued = registry.source_freshness(project, 101, None)?;
    assert!(queued.pending && !queued.paused && queued.active.is_none());
    registry.pause(project, true)?;
    let paused = registry.source_freshness(project, 101, None)?;
    assert!(paused.pending && paused.paused && paused.active.is_none());
    registry.pause(project, false)?;

    registry
        .claim_job_id(&lease, job.id)?
        .context("source not claimable")?;
    let running = registry.source_freshness(project, 102, None)?;
    assert_eq!(
        running.active,
        Some(RefreshJob {
            job_id: job.id,
            processed: 0,
            total: None,
        })
    );
    registry.observe_progress(
        WorkerIdentity {
            service: nonce(1),
            project,
            worker: nonce(9),
            fencing_generation: epoch,
        },
        &WorkProgress {
            job: job.id,
            grant: nonce(8),
            sequence: 1,
            phase: WorkPhase::Extracting,
            paused: false,
            stalled: false,
            elapsed_ms: 1,
            phase_elapsed_ms: 1,
            phase_totals_ms: Default::default(),
            last_advance_age_ms: None,
            unpaused_idle_ms: 0,
            captured_files: 0,
            extracted_files: 0,
            prepared_changes: 0,
            committed_changes: 0,
            publications: 0,
            verified_objects: 0,
            indexed_files: Some(3),
            total_files: Some(7),
            completed_semantic_units: None,
            publication: None,
        },
        103,
    )?;
    let counted = registry.source_freshness(project, 103, None)?;
    assert_eq!(
        counted.active,
        Some(RefreshJob {
            job_id: job.id,
            processed: 3,
            total: Some(7),
        })
    );
    // Pausing the folder suspends its running job.
    registry.pause(project, true)?;
    let suspended = registry.source_freshness(project, 104, None)?;
    assert!(suspended.pending && suspended.paused && suspended.active.is_none());
    registry.pause(project, false)?;
    // A job whose worker is gone has not finished and is not running.
    drop(lease);
    let mut lease = ProjectLease::acquire(directory.path(), project)?;
    registry.admit_worker(&mut lease)?;
    let abandoned = registry.source_freshness(project, 105, None)?;
    assert!(abandoned.pending && abandoned.active.is_none());
    Ok(())
}

#[test]
fn the_newest_finished_attempt_survives_other_jobs_receipt_rotation_and_restart() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let registration = folder("one")?;
    registry.register(&registration)?;
    let project = registration.binding;
    let mut lease = ProjectLease::acquire(directory.path(), project)?;
    registry.admit_worker(&mut lease)?;
    let run = |registry: &mut ServiceRegistry, lease: &ProjectLease, kind, key, outcome, now| {
        let job = registry.enqueue_internal(project, nonce(1), kind, nonce(key))?;
        registry
            .claim_job_id(lease, job.id)?
            .context("fixture job not claimable")?;
        registry.complete_job_at(lease, job.id, outcome, now)?;
        anyhow::Ok(job.id)
    };
    let unavailable = || JobOutcome::Failed {
        code: "source_unavailable".into(),
    };
    let failed = run(&mut registry, &lease, JobKind::Index, 2, unavailable(), 103)?;
    let expected = Some(SourceAttempt {
        job: Some(failed),
        attempt: Some(1),
        outcome: AttemptOutcome::Failed,
        publication: None,
        failure: Some(FailureCode::SourceUnavailable),
    });
    assert_eq!(
        registry.source_freshness(project, 104, None)?.attempt,
        expected
    );
    run(
        &mut registry,
        &lease,
        JobKind::Inspect,
        3,
        JobOutcome::Succeeded { revision: None },
        105,
    )?;
    assert_eq!(
        registry.source_freshness(project, 106, None)?.attempt,
        expected
    );
    // Receipt rotation removes the finished job, and its attempt number with
    // it. The failure is still known in the running service, and after the next
    // one starts.
    registry
        .connection
        .execute("DELETE FROM service_jobs WHERE id=?1", [failed.to_string()])?;
    let expected = expected.map(|attempt| SourceAttempt {
        attempt: None,
        ..attempt
    });
    assert_eq!(
        registry.source_freshness(project, 107, None)?.attempt,
        expected
    );
    drop(registry);
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    assert_eq!(
        registry.source_freshness(project, 108, None)?.attempt,
        expected
    );

    // A queued retry does not erase the failure it follows.
    let retry = registry.enqueue_internal(project, nonce(1), JobKind::Reconcile, nonce(4))?;
    let queued = registry.source_freshness(project, 109, None)?;
    assert!(queued.pending);
    assert_eq!(queued.attempt, expected);
    registry
        .claim_job_id(&lease, retry.id)?
        .context("retry not claimable")?;
    registry.complete_job_at(
        &lease,
        retry.id,
        JobOutcome::Succeeded { revision: None },
        110,
    )?;
    let success = registry.source_freshness(project, 111, None)?;
    assert!(!success.pending);
    assert_eq!(
        success.attempt,
        Some(SourceAttempt {
            job: Some(retry.id),
            attempt: Some(1),
            outcome: AttemptOutcome::Succeeded,
            publication: None,
            failure: None,
        })
    );
    let repeated = run(&mut registry, &lease, JobKind::Index, 5, unavailable(), 112)?;
    assert_ne!(repeated, failed);
    assert_eq!(
        registry
            .source_freshness(project, 113, None)?
            .attempt
            .and_then(|attempt| attempt.job),
        Some(repeated)
    );
    Ok(())
}

#[test]
fn canceled_and_corrupt_outcomes_stay_with_their_own_folder() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let (project, other) = (folder("one")?, folder("two")?);
    registry.register(&project)?;
    registry.register(&other)?;
    let job = registry.enqueue_internal(project.binding, nonce(1), JobKind::Index, nonce(2))?;
    registry.cancel_pending(job.id)?;
    assert_eq!(
        registry
            .source_freshness(project.binding, 100, None)?
            .attempt,
        Some(SourceAttempt {
            job: Some(job.id),
            attempt: Some(0),
            outcome: AttemptOutcome::Canceled,
            publication: None,
            failure: None,
        })
    );
    assert_eq!(
        registry.source_freshness(other.binding, 100, None)?.attempt,
        None
    );
    registry.connection.execute(
        "UPDATE service_source_outcomes SET state='succeeded' WHERE project=?1",
        [project.binding.to_string()],
    )?;
    // Drop the matching old job to ensure the persistent summary is tested.
    registry
        .connection
        .execute("DELETE FROM service_jobs WHERE id=?1", [job.id.to_string()])?;
    assert!(
        registry
            .source_freshness(project.binding, 101, None)
            .is_err()
    );
    Ok(())
}

#[test]
fn existing_terminal_source_jobs_seed_only_the_latest_source_summary() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let project = folder("one")?;
    registry.register(&project)?;
    let mut lease = ProjectLease::acquire(directory.path(), project.binding)?;
    registry.admit_worker(&mut lease)?;
    let mut latest = None;
    for (sequence, kind, outcome) in [
        (2, JobKind::Index, JobOutcome::Succeeded { revision: None }),
        (
            3,
            JobKind::Reconcile,
            JobOutcome::Failed {
                code: "source_unavailable".into(),
            },
        ),
        (
            4,
            JobKind::Inspect,
            JobOutcome::Succeeded { revision: None },
        ),
    ] {
        let job = registry.enqueue_internal(project.binding, nonce(1), kind, nonce(sequence))?;
        registry
            .claim_job_id(&lease, job.id)?
            .context("fixture job not claimable")?;
        registry.complete_job_at(&lease, job.id, outcome, 1000 + u64::from(sequence))?;
        if kind == JobKind::Reconcile {
            latest = Some(job.id);
        }
    }
    registry
        .connection
        .execute("DELETE FROM service_source_outcomes", [])?;
    drop(registry);
    let registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let attempt = registry
        .source_freshness(project.binding, 1005, None)?
        .attempt
        .context("latest outcome missing")?;
    assert_eq!(attempt.outcome, AttemptOutcome::Failed);
    assert_eq!(attempt.job, latest);
    assert_eq!(
        registry.connection.query_row(
            "SELECT count(*) FROM service_source_outcomes",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        1
    );
    Ok(())
}

#[test]
fn watching_is_vouched_for_only_by_the_current_native_configuration() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let registration = folder("one")?;
    registry.register(&registration)?;
    let project = registration.binding;
    let off = unbroken(&registry, project)?;
    let observed = registry.source_freshness(project, 100, Some(off))?;
    assert_eq!(
        (observed.watch, observed.reading),
        (WatchEvidence::Off, None)
    );
    let opening = registry.watch_opening(project, Some(off))?;
    assert_eq!((opening.mode, opening.mark), (WatchEvidence::Off, None));

    registry.configure_watch(project, true)?;
    // This report belongs to the configuration before watching was turned on.
    assert_eq!(
        registry.source_freshness(project, 100, Some(off))?.reading,
        None
    );
    // The registry does not yet record a complete native watch.
    let early = unbroken(&registry, project)?;
    assert_eq!(
        registry
            .source_freshness(project, 100, Some(early))?
            .reading,
        Some(without_epoch(early))
    );
    let epoch = watch_natively(&mut registry, project)?;
    let current = unbroken(&registry, project)?;
    let observed = registry.source_freshness(project, 101, Some(current))?;
    if NATIVE_WATCH_PROVES_CONTINUITY {
        assert_eq!(observed.watch, WatchEvidence::Native);
        assert_eq!(observed.reading, Some(current));
    } else {
        assert_eq!(observed.watch, WatchEvidence::Polled);
        assert_eq!(observed.reading, Some(without_epoch(current)));
    }
    assert_eq!(registry.source_freshness(project, 101, None)?.reading, None);
    // A scan that starts now records the same part of that report.
    let opening = registry.watch_opening(project, Some(current))?;
    assert_eq!(opening.configuration_epoch, epoch);
    assert_eq!(
        (opening.mode, opening.mark),
        if NATIVE_WATCH_PROVES_CONTINUITY {
            (WatchEvidence::Native, Some(current.mark))
        } else {
            (WatchEvidence::Polled, Some(without_epoch(current).mark))
        }
    );
    assert_eq!(registry.watch_opening(project, None)?.mark, None);
    for failure in [
        WatchFailure::EventOverflow,
        WatchFailure::RootUnavailable,
        WatchFailure::ProjectDirectoryLimit,
        WatchFailure::DepthLimit,
    ] {
        registry.record_watch_observation(
            project,
            epoch,
            0,
            WatchBackend::PeriodicFallback,
            Some(failure),
            102,
        )?;
        // A count that was seen stays a fact, but no epoch is claimed.
        assert_eq!(
            registry
                .source_freshness(project, 103, Some(current))?
                .reading,
            Some(without_epoch(current)),
            "{failure:?}"
        );
    }
    Ok(())
}

#[test]
fn size_and_platform_decide_whether_watching_can_vouch() {
    let intent = |enabled, failure| WatchObservation {
        enabled,
        requested_revision: 1,
        completed_revision: 1,
        automatic_retries_exhausted: false,
        automatic_retry_canceled: false,
        configuration_observed: true,
        configured_roots: 1,
        native_roots: 0,
        backend: WatchBackend::PeriodicFallback,
        failure,
        observed_unix_ms: None,
        last_reconciled_unix_ms: None,
        traversal: None,
        traversal_observed_unix_ms: None,
    };
    for proves in [true, false] {
        assert_eq!(evidence(&intent(false, None), proves), WatchEvidence::Off);
    }
    assert_eq!(evidence(&intent(true, None), true), WatchEvidence::Native);
    assert_eq!(evidence(&intent(true, None), false), WatchEvidence::Polled);
    for (failure, expected) in [
        (WatchFailure::EventOverflow, WatchEvidence::Native),
        (WatchFailure::BackendUnavailable, WatchEvidence::Native),
        (WatchFailure::RootUnavailable, WatchEvidence::Native),
        (WatchFailure::ProjectDirectoryLimit, WatchEvidence::Polled),
        (WatchFailure::GlobalPathBytesLimit, WatchEvidence::Polled),
        (WatchFailure::DepthLimit, WatchEvidence::Polled),
    ] {
        assert_eq!(
            evidence(&intent(true, Some(failure)), true),
            expected,
            "{failure:?}"
        );
    }
}

#[test]
fn a_notice_is_pending_in_the_watcher_then_in_the_registry() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let registration = folder("one")?;
    registry.register(&registration)?;
    let project = registration.binding;
    let mut lease = ProjectLease::acquire(directory.path(), project)?;
    registry.admit_worker(&mut lease)?;
    let epoch = watch_natively(&mut registry, project)?;
    registry.connection.execute(
        "UPDATE service_watch SET indexed=requested WHERE project=?1",
        [project.to_string()],
    )?;
    let quiet = unbroken(&registry, project)?;
    assert!(!registry.source_freshness(project, 2, Some(quiet))?.pending);
    let buffered = WatchReading {
        pending: true,
        ..quiet
    };
    assert!(
        registry
            .source_freshness(project, 2, Some(buffered))?
            .pending
    );
    assert!(registry.source_event(project, epoch, nonce(7), 1)?);
    assert!(registry.source_freshness(project, 3, Some(quiet))?.pending);
    Ok(())
}

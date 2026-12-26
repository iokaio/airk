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

/// Watching on, every root recorded as watched natively. The worker names the
/// roots before the watcher can say that it covers them.
fn watch_natively(registry: &mut ServiceRegistry, lease: &ProjectLease) -> Result<u64> {
    let project = lease.identity().0;
    registry.configure_watch(project, true)?;
    registry.record_watch_roots(lease, &[])?;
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
            kind: Some(JobKind::Index),
            work: Some(airk_core::service_progress::JobWork::Indexing),
            can_stop: Some(true),
            retry: Some(airk_core::service_progress::JobRetry::Automatic),
            ..RefreshJob::simple(job.id, 0, None)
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
            activity: None,
            work: None,
            unit: None,
            can_stop: None,
            retry: None,
            paused: false,
            stalled: false,
            elapsed_ms: 1,
            phase_elapsed_ms: 1,
            phase_totals_ms: Default::default(),
            last_advance_age_ms: None,
            unpaused_idle_ms: 0,
            discovered_files: None,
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
            kind: Some(JobKind::Index),
            work: Some(airk_core::service_progress::JobWork::Indexing),
            phase: Some(WorkPhase::Extracting),
            activity: None,
            unit: Some(airk_core::service_progress::ProgressUnit::FilesRead),
            can_stop: Some(true),
            retry: Some(airk_core::service_progress::JobRetry::Automatic),
            processed: 3,
            total: Some(7),
            elapsed_ms: Some(1),
            unpaused_idle_ms: Some(0),
            stalled: false,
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
fn watching_is_vouched_for_only_by_the_current_native_configuration() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let registration = folder("one")?;
    registry.register(&registration)?;
    let project = registration.binding;
    let mut lease = ProjectLease::acquire(directory.path(), project)?;
    registry.admit_worker(&mut lease)?;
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
    let epoch = watch_natively(&mut registry, &lease)?;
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
    let epoch = watch_natively(&mut registry, &lease)?;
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

#[test]
fn source_freshness_reports_moving_counts_without_total_and_non_reconcile_jobs() -> Result<()> {
    use airk_core::service_progress::WorkActivity;

    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(1))?;
    let registration = folder("progress")?;
    registry.register(&registration)?;
    let project = registration.binding;
    let mut lease = ProjectLease::acquire(directory.path(), project)?;
    let epoch = registry.admit_worker(&mut lease)?;
    let worker = WorkerIdentity {
        service: nonce(1),
        project,
        worker: nonce(9),
        fencing_generation: epoch,
    };

    // Indexing pass during Discovering and Extracting reports real moving counts
    // even while total_files is None.
    let index_job = registry.enqueue_internal(project, nonce(1), JobKind::Index, nonce(2))?;
    assert_eq!(registry.claim_job(&lease)?.unwrap().id, index_job.id);
    registry.observe_progress(
        worker,
        &WorkProgress {
            job: index_job.id,
            grant: nonce(8),
            sequence: 1,
            phase: WorkPhase::Discovering,
            activity: None,
            work: None,
            unit: None,
            can_stop: None,
            retry: None,
            paused: false,
            stalled: false,
            elapsed_ms: 4_000,
            phase_elapsed_ms: 4_000,
            phase_totals_ms: Default::default(),
            last_advance_age_ms: Some(100),
            unpaused_idle_ms: 100,
            discovered_files: Some(125),
            captured_files: 0,
            extracted_files: 0,
            prepared_changes: 0,
            committed_changes: 0,
            publications: 0,
            verified_objects: 0,
            indexed_files: None,
            total_files: None,
            completed_semantic_units: None,
            publication: None,
        },
        200,
    )?;
    let discovering = registry.source_freshness(project, 200, None)?;
    assert_eq!(
        discovering.active,
        Some(RefreshJob {
            job_id: index_job.id,
            kind: Some(JobKind::Index),
            work: Some(airk_core::service_progress::JobWork::Indexing),
            phase: Some(WorkPhase::Discovering),
            activity: None,
            unit: Some(airk_core::service_progress::ProgressUnit::FilesFound),
            can_stop: Some(true),
            retry: Some(airk_core::service_progress::JobRetry::Automatic),
            processed: 125,
            total: None,
            elapsed_ms: Some(4_000),
            unpaused_idle_ms: Some(100),
            stalled: false,
        })
    );

    // Finish index_job and run a Configure (applying exclusion) job.
    registry.complete_job(
        &lease,
        index_job.id,
        airk_core::service::JobOutcome::Succeeded { revision: None },
    )?;
    let (namespace, req_epoch) = registry.request_epoch()?;
    let configure_job = registry.enqueue_configuration(
        project,
        nonce(1),
        &airk_core::service::RequestKey {
            namespace,
            epoch: req_epoch,
            nonce: nonce(3),
        },
        &airk_core::service_configuration::ConfigurationRequest {
            incarnation: nonce(4),
            settings: Sha256Digest::from_bytes([1; 32]),
            prepare: false,
            configuration: airk_core::service_configuration::ProjectConfiguration::Unregister,
        },
        Sha256Digest::from_bytes([2; 32]),
    )?;
    assert_eq!(registry.claim_job(&lease)?.unwrap().id, configure_job.id);
    registry.observe_progress(
        worker,
        &WorkProgress {
            job: configure_job.id,
            grant: nonce(10),
            sequence: 1,
            phase: WorkPhase::Preparing,
            activity: Some(WorkActivity::ApplyingExclusion),
            work: None,
            unit: None,
            can_stop: None,
            retry: None,
            paused: false,
            stalled: false,
            elapsed_ms: 12_000,
            phase_elapsed_ms: 11_000,
            phase_totals_ms: Default::default(),
            last_advance_age_ms: Some(250),
            unpaused_idle_ms: 250,
            discovered_files: None,
            captured_files: 0,
            extracted_files: 0,
            prepared_changes: 64,
            committed_changes: 0,
            publications: 0,
            verified_objects: 0,
            indexed_files: None,
            total_files: Some(200),
            completed_semantic_units: None,
            publication: None,
        },
        300,
    )?;
    let configuring = registry.source_freshness(project, 300, None)?;
    assert_eq!(
        configuring.active,
        Some(RefreshJob {
            job_id: configure_job.id,
            kind: Some(JobKind::Configure),
            work: Some(airk_core::service_progress::JobWork::FolderSettings),
            phase: Some(WorkPhase::Preparing),
            activity: Some(WorkActivity::ApplyingExclusion),
            unit: Some(airk_core::service_progress::ProgressUnit::ExcludedFilesRemoved),
            can_stop: Some(true),
            retry: Some(airk_core::service_progress::JobRetry::None),
            processed: 64,
            total: Some(200),
            elapsed_ms: Some(12_000),
            unpaused_idle_ms: Some(250),
            stalled: false,
        })
    );
    Ok(())
}

#[test]
fn ruling1_s4_s5_native_classification_units_stale_progress_and_paused_exclusion() -> Result<()> {
    use airk_core::service_progress::{
        JobRetry, JobWork, ProgressUnit, WorkActivity, WorkPhase, WorkProgress,
    };

    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), nonce(20))?;
    let registration = folder("ruling1")?;
    let project = registration.binding;
    registry.register(&registration)?;
    let mut lease = ProjectLease::acquire(directory.path(), project)?;
    let epoch = registry.admit_worker(&mut lease)?;
    let worker = WorkerIdentity {
        service: nonce(20),
        project,
        worker: nonce(21),
        fencing_generation: epoch,
    };

    // 1. S5: Discovering 125 files -> unit=FilesFound, total=None; evidence reply strips count!
    let index_job = registry.enqueue_internal(project, nonce(20), JobKind::Index, nonce(22))?;
    assert_eq!(index_job.work, Some(JobWork::Indexing));
    assert_eq!(index_job.can_stop, Some(true));
    assert_eq!(registry.claim_job(&lease)?.unwrap().id, index_job.id);
    let base = |job: Sha256Digest, grant: u8, seq: u64, phase: WorkPhase| WorkProgress {
        job,
        grant: nonce(grant),
        sequence: seq,
        phase,
        activity: None,
        work: None,
        unit: None,
        can_stop: None,
        retry: None,
        paused: false,
        stalled: false,
        elapsed_ms: 5_000,
        phase_elapsed_ms: 5_000,
        phase_totals_ms: Default::default(),
        last_advance_age_ms: Some(100),
        unpaused_idle_ms: 100,
        discovered_files: None,
        captured_files: 0,
        extracted_files: 0,
        prepared_changes: 0,
        committed_changes: 0,
        publications: 0,
        verified_objects: 0,
        indexed_files: None,
        total_files: None,
        completed_semantic_units: None,
        publication: None,
    };
    registry.observe_progress(
        worker,
        &WorkProgress {
            discovered_files: Some(125),
            total_files: Some(4_100),
            ..base(index_job.id, 30, 1, WorkPhase::Discovering)
        },
        100,
    )?;
    let disc = registry
        .source_freshness(project, 100, None)?
        .active
        .unwrap();
    assert_eq!(disc.work, Some(JobWork::Indexing));
    assert_eq!(disc.unit, Some(ProgressUnit::FilesFound));
    assert_eq!(disc.processed, 125);
    assert_eq!(
        disc.total, None,
        "S5: Discovering must not pair total_files"
    );
    assert_eq!(
        disc.for_evidence_reply(),
        Some(RefreshJob::simple(index_job.id, 0, None)),
        "S5: evidence reply must not carry Discovering count as files done"
    );

    // 2. S5: Preparing 20 changes with total_files=4100 -> unit=ChangesPrepared, total=None!
    registry.observe_progress(
        worker,
        &WorkProgress {
            prepared_changes: 20,
            total_files: Some(4_100),
            ..base(index_job.id, 30, 2, WorkPhase::Preparing)
        },
        200,
    )?;
    let prep = registry
        .source_freshness(project, 200, None)?
        .active
        .unwrap();
    assert_eq!(prep.unit, Some(ProgressUnit::ChangesPrepared));
    assert_eq!(prep.processed, 20);
    assert_eq!(
        prep.total, None,
        "S5: ChangesPrepared must not pair with total_files=4100"
    );

    // 3. S5: Publishing 15 of 20 changes with total_files=4100 -> unit=ChangesCommitted, total=Some(20)!
    registry.observe_progress(
        worker,
        &WorkProgress {
            prepared_changes: 20,
            committed_changes: 15,
            total_files: Some(4_100),
            ..base(index_job.id, 30, 3, WorkPhase::Publishing)
        },
        300,
    )?;
    let pub_job = registry
        .source_freshness(project, 300, None)?
        .active
        .unwrap();
    assert_eq!(pub_job.unit, Some(ProgressUnit::ChangesCommitted));
    assert_eq!(pub_job.processed, 15);
    assert_eq!(
        pub_job.total,
        Some(20),
        "S5: ChangesCommitted total must be prepared_changes (20), not total_files (4100)"
    );

    // 4. Stale progress from an earlier worker generation is rejected after worker replacement!
    drop(lease);
    let mut lease2 = ProjectLease::acquire(directory.path(), project)?;
    let epoch2 = registry.admit_worker(&mut lease2)?;
    registry.recover_committed_jobs(
        &lease2,
        None,
        crate::service::registry::CommittedScan::Read(None),
    )?;
    assert_eq!(
        registry
            .claim_job_id(&lease2, index_job.id)?
            .unwrap()
            .fencing_generation,
        epoch2
    );
    let after_restart = registry
        .source_freshness(project, 400, None)?
        .active
        .unwrap();
    assert_eq!(
        after_restart.processed, 0,
        "S5/Astra: stale progress from prior worker generation must not be displayed on new attempt"
    );
    assert_eq!(after_restart.phase, None);
    registry.complete_job(
        &lease2,
        index_job.id,
        airk_core::service::JobOutcome::Succeeded { revision: None },
    )?;

    // 5. S5: Retiring 2 objects with total_files=10 -> unit=ObjectsReclaimed, total=None!
    let (ns, req_epoch) = registry.request_epoch()?;
    let idx_id = airk_core::index_catalog::IndexId::from_identity(nonce(31));
    let policy = airk_core::source_policy::SourcePolicy {
        schema: "airk.source-policy/1".into(),
        index_id: idx_id,
        owner_binding: project,
        namespace: "collections-1.4".into(),
        collection: "ruling1".into(),
        epoch: airk_core::index_catalog::CatalogRevision::INITIAL,
        roots: vec![airk_core::source_policy::SourceRoot {
            id: airk_core::index_catalog::SourceRootId::from_identity(nonce(35)),
            canonical_path: registration.root.clone(),
            aliases: vec![],
            owner: true,
        }],
        positive_includes: None,
        denies: vec![],
        generated_files: None,
    };
    let excl_job_id = super::super::jobs::insert_new_job(
        &registry.connection,
        project,
        nonce(20),
        &airk_core::service::RequestKey {
            namespace: ns,
            epoch: req_epoch,
            nonce: nonce(32),
        },
        JobKind::Configure,
        Some(&airk_core::service_configuration::ConfigurationWork {
            engine: Sha256Digest::from_bytes([2; 32]),
            request: airk_core::service_configuration::ConfigurationRequest {
                incarnation: nonce(33),
                settings: Sha256Digest::from_bytes([1; 32]),
                prepare: false,
                configuration:
                    airk_core::service_configuration::ProjectConfiguration::ApplySourcePolicy {
                        policy: Box::new(policy),
                        operation_id: nonce(34),
                    },
            },
        }),
    )?;
    let excl_job = registry.job(excl_job_id)?;
    assert_eq!(excl_job.work, Some(JobWork::ApplyingExclusion));
    assert_eq!(excl_job.can_stop, Some(false));
    assert_eq!(excl_job.retry, Some(JobRetry::Automatic));
    // Pause folder: ApplySourcePolicy still runs and remains visible in source_freshness (S3)!
    registry.pause(project, true)?;
    assert_eq!(
        registry.claim_job_id(&lease2, excl_job.id)?.unwrap().id,
        excl_job.id
    );
    let worker2 = WorkerIdentity {
        service: nonce(20),
        project,
        worker: nonce(22),
        fencing_generation: epoch2,
    };
    registry.observe_progress(
        worker2,
        &WorkProgress {
            activity: Some(WorkActivity::ApplyingExclusion),
            verified_objects: 2,
            total_files: Some(10),
            ..base(excl_job.id, 35, 1, WorkPhase::Retiring)
        },
        500,
    )?;
    let paused_excl = registry.source_freshness(project, 500, None)?;
    assert!(paused_excl.paused);
    let active_excl = paused_excl
        .active
        .expect("S3: running exclusion must remain active in source_freshness while paused");
    assert_eq!(active_excl.work, Some(JobWork::ApplyingExclusion));
    assert_eq!(active_excl.can_stop, Some(false));
    assert_eq!(active_excl.unit, Some(ProgressUnit::ObjectsChecked));
    assert_eq!(active_excl.processed, 2);
    assert_eq!(
        active_excl.total, None,
        "B6: exclusion ObjectsChecked must not pair with total_files=10"
    );
    assert_eq!(active_excl.for_evidence_reply(), None);
    registry.complete_job(
        &lease2,
        excl_job.id,
        airk_core::service::JobOutcome::Succeeded { revision: None },
    )?;
    registry.pause(project, false)?;

    // 5b. B4: Repair job classified as Indexing with 1 fresh + 9 reused files reports 10 of 20 files_read.
    let repair_idx_id = Sha256Digest::from_bytes([195; 32]);
    registry.connection.execute(
        "INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,'repair','running',?3,1)",
        rusqlite::params![repair_idx_id.to_string(), project.to_string(), i64::try_from(epoch2)?],
    )?;
    registry.connection.execute(
        "INSERT INTO service_job_source(job,revision) VALUES(?1,1)",
        rusqlite::params![repair_idx_id.to_string()],
    )?;
    let repair_idx_job = registry.job(repair_idx_id)?;
    assert_eq!(repair_idx_job.work, Some(JobWork::Indexing));
    registry.observe_progress(
        worker2,
        &WorkProgress {
            captured_files: 10,
            extracted_files: 1,
            indexed_files: Some(10),
            total_files: Some(20),
            ..base(repair_idx_job.id, 36, 1, WorkPhase::Extracting)
        },
        510,
    )?;
    let repair_fresh = registry.source_freshness(project, 510, None)?;
    let repair_active = repair_fresh
        .active
        .expect("B4: indexing Repair job must appear in source_freshness");
    assert_eq!(repair_active.work, Some(JobWork::Indexing));
    assert_eq!(repair_active.unit, Some(ProgressUnit::FilesRead));
    assert_eq!(repair_active.processed, 10);
    assert_eq!(repair_active.total, Some(20));
    registry.connection.execute(
        "DELETE FROM service_jobs WHERE id=?1",
        [repair_idx_job.id.to_string()],
    )?;

    // 6. S4: Repair job without source row (Verify / Recover plan) is NEVER Refreshing or in evidence reply!
    let verify_repair_id = Sha256Digest::from_bytes([40; 32]);
    registry.connection.execute(
        "INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,'repair','running',?3,1)",
        rusqlite::params![verify_repair_id.to_string(), project.to_string(), i64::try_from(epoch2)?],
    )?;
    let repair_obs = registry.source_freshness(project, 600, None)?;
    let repair_job = repair_obs.active.expect("running repair job");
    assert!(
        !repair_job.is_reconcile(),
        "S4: Repair without source row must NOT be an indexing pass"
    );
    assert_eq!(
        repair_job.for_evidence_reply(),
        None,
        "S4: non-indexing Repair must be omitted from evidence replies"
    );
    Ok(())
}

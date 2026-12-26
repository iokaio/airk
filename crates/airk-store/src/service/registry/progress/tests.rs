// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service::ProjectLease;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{JobKind, JobOutcome, ProjectRegistration},
    service_progress::WorkPhase,
};
fn nonce(n: u8) -> Incarnation {
    Incarnation::from_bytes([n; 16])
}
fn progress(job: Sha256Digest) -> WorkProgress {
    WorkProgress {
        job,
        grant: nonce(3),
        sequence: 1,
        phase: WorkPhase::Extracting,
        activity: None,
        work: None,
        unit: None,
        can_stop: None,
        retry: None,
        paused: false,
        stalled: false,
        elapsed_ms: 5,
        phase_elapsed_ms: 5,
        phase_totals_ms: Default::default(),
        last_advance_age_ms: Some(0),
        unpaused_idle_ms: 0,
        discovered_files: None,
        captured_files: 1,
        extracted_files: 1,
        prepared_changes: 0,
        committed_changes: 0,
        publications: 0,
        verified_objects: 0,
        indexed_files: None,
        total_files: None,
        completed_semantic_units: None,
        publication: None,
    }
}
#[test]
fn cached_progress_is_fenced_monotonic_and_does_not_invent_completion_after_restart() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(root.path(), nonce(1))?;
    let registration =
        ProjectRegistration::new("/source".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    let job = registry.enqueue_internal(project, nonce(1), JobKind::Index, nonce(2))?;
    let mut lease = ProjectLease::acquire(root.path(), project)?;
    let epoch = registry.admit_worker(&mut lease)?;
    let identity = WorkerIdentity {
        service: nonce(1),
        worker: nonce(4),
        project,
        fencing_generation: epoch,
    };
    let snapshot = progress(job.id);
    assert!(
        registry
            .observe_progress(identity, &snapshot, 1000)
            .is_err()
    );
    registry.claim_job_id(&lease, job.id)?;
    registry.observe_progress(identity, &snapshot, 1000)?;
    let mut stale = snapshot.clone();
    stale.elapsed_ms = 4;
    stale.phase_elapsed_ms = 4;
    assert!(registry.observe_progress(identity, &stale, 1001).is_err());
    let mut wrong = snapshot.clone();
    wrong.grant = nonce(5);
    assert!(registry.observe_progress(identity, &wrong, 1001).is_err());
    let mut regressed = snapshot.clone();
    regressed.sequence += 1;
    regressed.captured_files = 0;
    regressed.extracted_files = 0;
    assert!(
        registry
            .observe_progress(identity, &regressed, 1001)
            .is_err()
    );
    registry.complete_job(&lease, job.id, JobOutcome::Succeeded { revision: None })?;
    let cached = registry.progress_observation(project)?.unwrap();
    assert_eq!(cached.job.state, JobState::Succeeded);
    assert_eq!(
        cached.progress.phase,
        WorkPhase::Extracting,
        "terminal receipt fabricated a completed progress report"
    );
    assert_eq!(cached.progress.total_files, None);
    drop(registry);
    drop(lease);
    let mut registry = ServiceRegistry::open(root.path(), nonce(6))?;
    let mut replacement = ProjectLease::acquire(root.path(), project)?;
    let epoch = registry.admit_worker(&mut replacement)?;
    let cached = registry.progress_observation(project)?.unwrap();
    assert_eq!(cached.current_fencing_generation, epoch);
    assert_eq!(cached.worker, identity);
    assert!(epoch > cached.worker.fencing_generation);
    assert!(
        registry
            .observe_progress(identity, &snapshot, 2000)
            .is_err()
    );
    let next = registry.enqueue_internal(project, nonce(6), JobKind::Index, nonce(7))?;
    registry.claim_job_id(&replacement, next.id)?;
    let newer = WorkerIdentity {
        service: nonce(6),
        worker: nonce(8),
        project,
        fencing_generation: epoch,
    };
    let second = progress(next.id);
    registry.observe_progress(newer, &second, 2000)?;
    drop(replacement);
    let mut replacement = ProjectLease::acquire(root.path(), project)?;
    let epoch = registry.admit_worker(&mut replacement)?;
    registry.recover_jobs(&replacement)?;
    registry.claim_job_id(&replacement, next.id)?;
    let resumed = WorkerIdentity {
        worker: nonce(9),
        fencing_generation: epoch,
        ..newer
    };
    let mut restarted = progress(next.id);
    restarted.grant = nonce(10);
    restarted.sequence = 0;
    restarted.elapsed_ms = 0;
    restarted.phase_elapsed_ms = 0;
    registry.observe_progress(resumed, &restarted, 3000)?;
    assert_eq!(
        registry.progress_observation(project)?.unwrap().worker,
        resumed
    );
    Ok(())
}

#[test]
fn retained_progress_rejects_persisted_vector_count_fields() -> Result<()> {
    let root = tempfile::tempdir()?;
    let service = nonce(1);
    let mut registry = ServiceRegistry::open(root.path(), service)?;
    let registration =
        ProjectRegistration::new("/source".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    let job = registry.enqueue_internal(project, service, JobKind::Index, nonce(2))?;
    let mut lease = ProjectLease::acquire(root.path(), project)?;
    let identity = WorkerIdentity {
        service,
        worker: nonce(4),
        project,
        fencing_generation: registry.admit_worker(&mut lease)?,
    };
    registry.claim_job_id(&lease, job.id)?;
    let mut snapshot = progress(job.id);
    registry.observe_progress(identity, &snapshot, 1000)?;

    const READ_BLOB: &str = "SELECT observation FROM service_progress WHERE project=?1";
    const REPLACE_BLOB: &str = "UPDATE service_progress SET observation=?1 WHERE project=?2";
    let binding = project.to_string();
    let retained: Vec<u8> = registry
        .connection
        .query_row(READ_BLOB, [&binding], |row| row.get(0))?;
    let mut retained_json: serde_json::Value = serde_json::from_slice(&retained)?;
    let saved_progress = retained_json["progress"].as_object_mut().unwrap();
    assert!(!saved_progress.contains_key("vector_selected_files"));
    assert!(!saved_progress.contains_key("vector_completed_files"));
    saved_progress.insert("vector_selected_files".into(), 7.into());
    saved_progress.insert("vector_completed_files".into(), 3.into());
    let extended = serde_json::to_vec(&retained_json)?;
    assert!(extended.len() <= 4096);
    registry
        .connection
        .execute(REPLACE_BLOB, params![&extended, &binding])?;

    // An executable rollback opens the same database. Successful registry open
    // and valid SQLite layout do not make the extended JSON readable.
    drop(registry);
    let mut registry = ServiceRegistry::open(root.path(), service)?;
    let read_error = registry.progress_observation(project).unwrap_err();
    snapshot.sequence += 1;
    let write_error = registry
        .observe_progress(identity, &snapshot, 1001)
        .unwrap_err();
    for error in [read_error, write_error] {
        let message = error.to_string();
        assert!(
            message.contains("unknown field `vector_selected_files`")
                || message.contains("unknown field `vector_completed_files`"),
            "{message}"
        );
    }
    let rejected: Vec<u8> = registry
        .connection
        .query_row(READ_BLOB, [&binding], |row| row.get(0))?;
    assert_eq!(rejected, extended);

    registry
        .connection
        .execute(REPLACE_BLOB, params![&retained, &binding])?;
    let restored = registry.progress_observation(project)?.unwrap();
    assert_eq!(restored.progress.sequence, 1);
    registry.observe_progress(identity, &snapshot, 1001)?;
    let updated = registry.progress_observation(project)?.unwrap();
    assert_eq!(updated.progress.sequence, 2);
    Ok(())
}

#[test]
fn stale_progress_sample_from_earlier_worker_is_suppressed_after_restart_and_reclaim() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(root.path(), nonce(21))?;
    let registration =
        ProjectRegistration::new("/source".into(), "/derived".into(), "stale-b3".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    let job = registry.enqueue_internal(project, nonce(21), JobKind::Index, nonce(22))?;

    // Worker 1 claims the job and records progress (prepared_changes=40).
    let mut lease1 = ProjectLease::acquire(root.path(), project)?;
    let gen1 = registry.admit_worker(&mut lease1)?;
    registry.claim_job_id(&lease1, job.id)?.unwrap();
    let worker1 = WorkerIdentity {
        service: nonce(21),
        worker: nonce(23),
        project,
        fencing_generation: gen1,
    };
    let mut sample1 = progress(job.id);
    sample1.prepared_changes = 40;
    registry.observe_progress(worker1, &sample1, 1000)?;
    assert_eq!(
        registry
            .progress_observation(project)?
            .unwrap()
            .progress
            .prepared_changes,
        40
    );

    // Worker 1 disappears; worker 2 starts (gen2 > gen1), recovers the job, and re-claims it
    // WITHOUT writing a first progress sample yet.
    drop(lease1);
    let mut lease2 = ProjectLease::acquire(root.path(), project)?;
    let gen2 = registry.admit_worker(&mut lease2)?;
    assert!(gen2 > gen1);
    registry.recover_jobs(&lease2)?;
    assert!(
        registry.progress_observation(project)?.is_none(),
        "B3: recovered pending job must not surface earlier worker's saved progress sample"
    );
    registry.claim_job_id(&lease2, job.id)?.unwrap();
    assert!(
        registry.progress_observation(project)?.is_none(),
        "B3: re-claimed running job before first progress must not inherit earlier worker's counts"
    );

    // Once worker 2 reports its own progress, progress_observation returns the fresh sample.
    let worker2 = WorkerIdentity {
        service: nonce(21),
        worker: nonce(24),
        project,
        fencing_generation: gen2,
    };
    let mut sample2 = progress(job.id);
    sample2.grant = nonce(25);
    sample2.sequence = 0;
    sample2.prepared_changes = 3;
    registry.observe_progress(worker2, &sample2, 2000)?;
    let fresh = registry.progress_observation(project)?.unwrap();
    assert_eq!(fresh.worker, worker2);
    assert_eq!(fresh.job.fencing_generation, gen2);
    assert_eq!(fresh.progress.prepared_changes, 3);
    Ok(())
}

#[test]
fn c4_same_lease_reclaim_clears_prior_attempt_stalled_sample_accepts_new_grant_and_still_refuses_crossed_grant()
-> Result<()> {
    let root = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(root.path(), nonce(31))?;
    let registration =
        ProjectRegistration::new("/source".into(), "/derived".into(), "c4-same-lease".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    let job = registry.enqueue_internal(project, nonce(31), JobKind::Index, nonce(32))?;

    // Hold ONE lease throughout (same worker identity and fencing generation).
    let mut lease = ProjectLease::acquire(root.path(), project)?;
    let epoch = registry.admit_worker(&mut lease)?;
    let worker = WorkerIdentity {
        service: nonce(31),
        worker: nonce(33),
        project,
        fencing_generation: epoch,
    };

    // Attempt 1: claim and record stalled progress with grant A and high counts.
    let attempt1 = registry.claim_job_id(&lease, job.id)?.unwrap();
    assert_eq!(attempt1.attempts, 1);
    let mut stalled_sample = progress(job.id);
    stalled_sample.grant = nonce(34);
    stalled_sample.sequence = 5;
    stalled_sample.prepared_changes = 40;
    stalled_sample.stalled = true;
    registry.observe_progress(worker, &stalled_sample, 1_000)?;

    // Crossed grant within the SAME attempt must still be refused!
    let mut crossed = progress(job.id);
    crossed.grant = nonce(35);
    crossed.sequence = 6;
    assert!(
        registry.observe_progress(worker, &crossed, 1_001).is_err(),
        "C4: crossed grant within one attempt must still be refused"
    );

    // Cooperative deferral puts the job back to Pending.
    assert!(registry.defer_job_failure(
        &lease,
        job.id,
        "work_stalled",
        &crate::service::registry::RecoveryCondition::Delay,
        2_000,
    )?);
    assert!(
        registry.progress_observation(project)?.is_none(),
        "C4: deferred pending job must not expose prior attempt's stalled counts"
    );

    // Release the delay and re-claim the SAME job on the SAME lease (same fencing generation!).
    let due = registry.waiting_recoveries(10_000_000_000)?;
    assert_eq!(due.len(), 1);
    registry.check_recovery(job.id, true, 100_000)?;
    let attempt2 = registry.claim_job_id(&lease, job.id)?.unwrap();
    assert_eq!(attempt2.attempts, 2);
    assert_eq!(attempt2.fencing_generation, epoch);

    // Immediately after re-claim (before first progress): NO stale counts or stall mark!
    assert!(
        registry.progress_observation(project)?.is_none(),
        "C4: re-claimed job on same lease must clear earlier attempt's sample atomically"
    );

    // New grant with LOWER counts on the SAME lease/generation must be ACCEPTED!
    let mut fresh = progress(job.id);
    fresh.grant = nonce(36);
    fresh.sequence = 0;
    fresh.elapsed_ms = 1;
    fresh.phase_elapsed_ms = 1;
    fresh.prepared_changes = 2;
    fresh.captured_files = 1;
    fresh.extracted_files = 1;
    fresh.stalled = false;
    registry.observe_progress(worker, &fresh, 3_000)?;
    let observed = registry.progress_observation(project)?.unwrap();
    assert_eq!(observed.job.attempts, 2);
    assert_eq!(observed.progress.grant, nonce(36));
    assert_eq!(observed.progress.prepared_changes, 2);
    assert!(!observed.progress.stalled);
    Ok(())
}

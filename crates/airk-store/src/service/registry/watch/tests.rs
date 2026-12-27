// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Incarnation,
    service::{JobKind, JobOutcome, ProjectRegistration},
};

fn nonce(value: u8) -> Incarnation {
    Incarnation::from_bytes([value; 16])
}

#[test]
fn retained_cleanup_source_roots_include_inactive_registration_and_refuse_unknown_scope()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(91))?;
    let registration =
        ProjectRegistration::new("/original".into(), "/derived".into(), "retained".into())?;
    registry.register(&registration)?;
    assert!(
        registry
            .retained_source_roots(registration.binding)
            .is_err(),
        "missing watcher data must not imply primary-root-only selection"
    );
    registry.configure_watch(registration.binding, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), registration.binding)?;
    registry.admit_worker(&mut lease)?;
    registry.record_watch_roots(&lease, &["/additional".into()])?;
    let observed = registry.retained_source_roots(registration.binding)?;
    assert_eq!(observed, vec!["/additional", "/original"]);
    registry.connection.execute(
        "UPDATE projects SET registered=0 WHERE binding=?1",
        [registration.binding.to_string()],
    )?;
    assert!(registry.watch(registration.binding).is_err());
    assert_eq!(
        registry.retained_source_roots(registration.binding)?,
        observed
    );
    let before: i64 = registry
        .connection
        .query_row("SELECT total_changes()", [], |row| row.get(0))?;
    assert_eq!(
        registry.retained_source_roots(registration.binding)?,
        observed
    );
    assert_eq!(
        registry
            .connection
            .query_row("SELECT total_changes()", [], |row| row.get::<_, i64>(0))?,
        before,
        "source guard must stay read-only"
    );
    registry.connection.execute(
        "UPDATE service_watch SET roots=x'5b' WHERE project=?1",
        [registration.binding.to_string()],
    )?;
    assert!(
        registry
            .retained_source_roots(registration.binding)
            .is_err()
    );
    Ok(())
}

#[test]
fn traversal_diagnostics_log_only_transitions_survive_restart_and_clear_only_verified_roots()
-> Result<()> {
    use airk_core::service_watch::UnreadableDirectory;
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let registration =
        ProjectRegistration::new("/original".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    registry.configure_watch(project, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    registry.record_watch_roots(&lease, &["/additional".into()])?;
    let epoch = registry.watch(project)?.configuration_epoch;
    let report = WatchTraversal {
        unreadable: vec![UnreadableDirectory {
            root: 0,
            path: "/original/artifacts/unreadable".into(),
            reason: "permission_denied".into(),
        }],
        incomplete_roots: vec![0],
        truncated: false,
    };
    assert_eq!(
        registry.record_watch_traversal(project, epoch, &report, 1000)?,
        Some(true)
    );
    assert_eq!(
        registry.record_watch_traversal(project, epoch, &report, 2000)?,
        None
    );
    drop(registry);
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    registry.reset_native_watch_observations()?;
    assert_eq!(
        registry.record_watch_traversal(project, epoch, &report, 3000)?,
        None
    );
    // A different failure/budget prevents finishing the root. Absence of this
    // path from the latest walk is not evidence that its access recovered.
    let incomplete = WatchTraversal {
        incomplete_roots: vec![0],
        ..Default::default()
    };
    assert_eq!(
        registry.record_watch_traversal(project, epoch, &incomplete, 4000)?,
        None
    );
    assert_eq!(
        registry
            .watch(project)?
            .observation
            .traversal
            .unwrap()
            .unreadable,
        report.unreadable
    );
    // Root zero succeeds, although another root has an unrelated budget failure.
    let recovered = WatchTraversal {
        incomplete_roots: vec![1],
        ..Default::default()
    };
    assert_eq!(
        registry.record_watch_traversal(project, epoch, &recovered, 5000)?,
        Some(false)
    );
    assert_eq!(
        registry.record_watch_traversal(project, epoch, &recovered, 6000)?,
        None
    );
    assert!(
        registry
            .watch(project)?
            .observation
            .traversal
            .unwrap()
            .unreadable
            .is_empty()
    );
    let mut foreign = report.clone();
    foreign.unreadable[0].path = "/other/private".into();
    assert!(
        registry
            .record_watch_traversal(project, epoch, &foreign, 7000)
            .is_err()
    );
    assert!(
        registry
            .record_watch_traversal(project, epoch + 1, &report, 7000)
            .is_err()
    );
    assert_eq!(
        registry.record_watch_traversal(project, epoch, &report, 8000)?,
        Some(true)
    );
    let mut bounded = WatchTraversal {
        incomplete_roots: vec![0],
        ..Default::default()
    };
    for index in 0..20 {
        bounded.push(UnreadableDirectory {
            root: 0,
            path: format!("/original/dir-{index}"),
            reason: "io_error".into(),
        });
    }
    bounded.validate()?;
    assert_eq!(bounded.unreadable.len(), 8);
    assert!(bounded.truncated);
    registry.record_watch_roots(&lease, &[])?;
    assert!(
        registry.watch(project)?.observation.traversal.is_none(),
        "old-root diagnostics cannot cross a configuration epoch"
    );
    Ok(())
}

#[test]
fn source_event_receipts_survive_restart_and_fence_configuration_changes() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let registration =
        ProjectRegistration::new("/original".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    registry.configure_watch(project, true)?;
    let epoch = registry.watch(project)?.configuration_epoch;
    assert!(registry.source_event(project, epoch, nonce(7), 1)?);
    assert!(!registry.source_event(project, epoch, nonce(7), 1)?);
    assert!(registry.source_event(project, epoch, nonce(7), 3)?);
    assert!(!registry.source_event(project, epoch, nonce(7), 2)?);
    assert!(registry.source_event(project, epoch, nonce(7), 0).is_err());
    let revision = registry.watch(project)?.observation.requested_revision;
    drop(registry);
    let mut registry = ServiceRegistry::open(owner.path(), nonce(2))?;
    assert!(!registry.source_event(project, epoch, nonce(7), 3)?);
    assert_eq!(
        registry.watch(project)?.observation.requested_revision,
        revision
    );
    // A new privately authenticated watcher starts its own sequence.
    assert!(registry.source_event(project, epoch, nonce(8), 1)?);
    registry.configure_watch(project, false)?;
    assert!(!registry.source_event(project, epoch, nonce(8), 2)?);
    registry.configure_watch(project, true)?;
    assert!(!registry.source_event(project, epoch, nonce(8), 2)?);
    let current = registry.watch(project)?;
    assert!(registry.source_event(project, current.configuration_epoch, nonce(8), 2)?);
    assert_eq!(
        registry.watch(project)?.observation.requested_revision,
        current.observation.requested_revision + 1
    );
    Ok(())
}

#[test]
fn startup_failure_settlement_requires_exclusive_unadmitted_ownership() -> Result<()> {
    use airk_core::service::JobState;
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let registration =
        ProjectRegistration::new("/original".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    registry.configure_watch(project, true)?;
    let job = registry.enqueue_source_reconcile(project, nonce(1), nonce(2), 1, 1000)?;
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    assert!(
        registry
            .fail_pending_start(&lease, "worker_start_failed")
            .is_err()
    );
    assert_eq!(registry.job(job.id)?.state, JobState::Pending);
    registry
        .claim_job_id(&lease, job.id)?
        .context("job not claimable")?;
    drop(lease);
    let unadmitted = ProjectLease::acquire(owner.path(), project)?;
    assert!(
        registry
            .fail_pending_start(&unadmitted, "worker_start_failed")
            .is_err()
    );
    assert_eq!(registry.job(job.id)?.state, JobState::Running);
    drop(unadmitted);
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    registry.recover_jobs(&lease)?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("interrupted job not recovered")?;
    registry.complete_job(&lease, job.id, JobOutcome::Succeeded { revision: None })?;
    registry.source_changed(project, registry.watch(project)?.configuration_epoch)?;
    let pending = registry.enqueue_source_reconcile(project, nonce(1), nonce(3), 2, 100_000)?;
    drop(lease);
    let unadmitted = ProjectLease::acquire(owner.path(), project)?;
    assert_eq!(
        registry.fail_pending_start(&unadmitted, "worker_start_failed")?,
        1
    );
    assert_eq!(registry.job(pending.id)?.state, JobState::Failed);
    assert_eq!(registry.watch(project)?.observation.completed_revision, 1);
    assert_eq!(
        registry.fail_pending_start(&unadmitted, "worker_start_failed")?,
        0
    );
    Ok(())
}

#[test]
fn source_completion_acknowledges_its_capture_and_preserves_later_events_and_root_fencing()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let registration =
        ProjectRegistration::new("/original".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    assert!(!registry.watch(project)?.observation.enabled);
    assert!(!registry.watch(project)?.observation.configuration_observed);
    registry.configure_watch(project, true)?;
    registry.configure_watch(project, true)?;
    assert_eq!(registry.watch(project)?.observation.requested_revision, 1);
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    registry.record_watch_roots(&lease, &["/additional".into()])?;
    let watched = registry.watch(project)?;
    assert_eq!(watched.observation.requested_revision, 2);
    assert!(
        registry
            .source_changed(project, watched.configuration_epoch - 1)
            .is_err()
    );
    registry.source_changed(project, watched.configuration_epoch)?;
    assert_eq!(
        registry.due_source_projects(None, 1000, 32)?,
        vec![(project, 3)]
    );
    let first = registry.enqueue_source_reconcile(project, nonce(1), nonce(2), 3, 1000)?;
    assert_eq!(
        registry
            .enqueue_source_reconcile(project, nonce(1), nonce(2), 3, 1000)?
            .id,
        first.id
    );
    assert!(
        registry
            .enqueue_source_reconcile(project, nonce(1), nonce(3), 3, 100_000)
            .is_err()
    );
    registry
        .claim_job_id(&lease, first.id)?
        .context("source job was not claimable")?;
    registry.source_event(project, watched.configuration_epoch, nonce(9), 1)?;
    registry.complete_job_at(
        &lease,
        first.id,
        JobOutcome::Succeeded { revision: None },
        2000,
    )?;
    let state = registry.watch(project)?.observation;
    assert_eq!((state.completed_revision, state.requested_revision), (3, 4));
    assert_eq!(state.last_reconciled_unix_ms, Some(2000));
    let second = registry.enqueue_source_reconcile(project, nonce(1), nonce(4), 4, 100_000)?;
    registry
        .claim_job_id(&lease, second.id)?
        .context("later source job was not claimable")?;
    registry.complete_job_at(
        &lease,
        second.id,
        JobOutcome::Succeeded { revision: None },
        101_000,
    )?;
    assert!(registry.due_source_projects(None, 200_000, 32)?.is_empty());
    registry.record_watch_roots(&lease, &["/additional".into()])?;
    assert_eq!(
        registry.watch(project)?.observation.requested_revision,
        4,
        "identical roots created new desired work"
    );
    drop(registry);
    let mut registry = ServiceRegistry::open(owner.path(), nonce(5))?;
    assert_eq!(registry.watch(project)?.observation.completed_revision, 4);
    drop(lease);
    let mut replacement = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut replacement)?;
    assert_eq!(
        registry.watch(project)?.additional_roots,
        vec!["/additional"]
    );
    Ok(())
}

#[test]
fn source_cancellation_pause_and_retry_exhaustion_survive_restart_without_losing_desired_work()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let registration =
        ProjectRegistration::new("/original".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    registry.configure_watch(project, true)?;
    let epoch = registry.watch(project)?.configuration_epoch;
    let canceled = registry.enqueue_source_reconcile(project, nonce(1), nonce(2), 1, 1000)?;
    registry.cancel_pending(canceled.id)?;
    assert!(registry.due_source_projects(None, 100_000, 32)?.is_empty());
    registry.source_changed(project, epoch)?;
    registry.pause(project, true)?;
    assert!(registry.due_source_projects(None, 100_000, 32)?.is_empty());
    registry.source_changed(project, epoch)?;
    registry.pause(project, false)?;
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    for attempt in 3..=5 {
        assert_eq!(
            registry.due_source_projects(None, u64::from(attempt) * 100_000, 32)?,
            vec![(project, 3)]
        );
        let job = registry.enqueue_source_reconcile(
            project,
            nonce(1),
            nonce(attempt),
            3,
            u64::from(attempt) * 100_000,
        )?;
        registry
            .claim_job_id(&lease, job.id)?
            .context("retry was not claimable")?;
        registry.complete_job_at(
            &lease,
            job.id,
            JobOutcome::Failed {
                code: "source_fixture_failure".into(),
            },
            u64::from(attempt) * 100_000 + 1000,
        )?;
    }
    // After 3 failures (step=3, next_ms = 301_000 + 60_000 = 361_000), the
    // folder waits until its backoff expires instead of stopping permanently.
    assert!(registry.due_source_projects(None, 350_000, 32)?.is_empty());
    drop(registry);
    let mut registry = ServiceRegistry::open(owner.path(), nonce(6))?;
    assert_eq!(registry.watch(project)?.observation.requested_revision, 3);
    assert_eq!(registry.watch(project)?.observation.completed_revision, 0);
    // The backoff schedule survives restart.
    assert!(registry.due_source_projects(None, 350_000, 32)?.is_empty());
    // A filesystem hint does not reset the backoff step, and while waiting the
    // project is not permanently exhausted; once the backoff expires it is due.
    registry.source_changed(project, epoch)?;
    assert!(
        !registry
            .watch(project)?
            .observation
            .automatic_retries_exhausted
    );
    assert_eq!(registry.due_source_projects(None, 1_000_000, 32)?.len(), 1);
    registry.configure_watch(project, false)?;
    let manual = registry.enqueue_internal(project, nonce(6), JobKind::Index, nonce(7))?;
    registry
        .claim_job_id(&lease, manual.id)?
        .context("manual source job was not claimable")?;
    registry.complete_job_at(
        &lease,
        manual.id,
        JobOutcome::Succeeded { revision: None },
        2_000_000,
    )?;
    assert_eq!(registry.watch(project)?.observation.completed_revision, 3);
    Ok(())
}

#[test]
fn watch_root_failure_is_conservative_idempotent_and_recovery_invalidates_native_coverage()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let registration =
        ProjectRegistration::new("/original".into(), "/derived".into(), "fixture".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    registry.configure_watch(project, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    registry.record_watch_roots(&lease, &[])?;
    let watched = registry.watch(project)?;
    registry.record_watch_observation(
        project,
        watched.configuration_epoch,
        1,
        WatchBackend::Native,
        None,
        1000,
    )?;
    registry.invalidate_watch_roots(&lease)?;
    let failed = registry.watch(project)?;
    assert!(!failed.observation.configuration_observed);
    assert_eq!(
        failed.observation.failure,
        Some(WatchFailure::MetadataUnavailable)
    );
    registry.invalidate_watch_roots(&lease)?;
    assert_eq!(
        registry.watch(project)?.observation.requested_revision,
        failed.observation.requested_revision
    );
    registry.record_watch_roots(&lease, &["/recovered".into()])?;
    let recovered = registry.watch(project)?;
    assert!(recovered.observation.configuration_observed);
    assert_eq!(
        recovered.observation.backend,
        WatchBackend::PeriodicFallback
    );
    assert_eq!(recovered.observation.native_roots, 0);
    assert_eq!(recovered.observation.observed_unix_ms, None);
    assert!(
        registry
            .record_watch_observation(
                project,
                watched.configuration_epoch,
                1,
                WatchBackend::Native,
                None,
                2000
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn retire_missing_source_cancels_work_preserves_other_projects_and_fences_stale_reports()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    for name in ["control", "source", "data", "other-source", "other-data"] {
        std::fs::create_dir(base.join(name))?;
    }
    let control = base.join("control");
    let mut registry = ServiceRegistry::open(&control, nonce(1))?;
    let registration = ProjectRegistration::new(
        base.join("source").to_str().unwrap().into(),
        base.join("data").to_str().unwrap().into(),
        "missing".into(),
    )?;
    let other = ProjectRegistration::new(
        base.join("other-source").to_str().unwrap().into(),
        base.join("other-data").to_str().unwrap().into(),
        "other".into(),
    )?;
    let project = registration.binding;
    registry.register(&registration)?;
    registry.register(&other)?;
    registry.configure_watch(project, true)?;
    let mut lease = ProjectLease::acquire(&control, project)?;
    registry.admit_worker(&mut lease)?;
    let running = registry.enqueue_internal(project, nonce(1), JobKind::Index, nonce(2))?;
    registry
        .claim_job_id(&lease, running.id)?
        .context("source job not claimed")?;
    let queued = registry.enqueue_internal(project, nonce(1), JobKind::Verify, nonce(3))?;
    let sibling = registry.enqueue_internal(other.binding, nonce(1), JobKind::Index, nonce(4))?;
    let observed = registry.watch(project)?;
    std::fs::remove_dir(base.join("source"))?;
    // A configuration change invalidates the prior observation.
    registry.configure_watch(project, false)?;
    assert!(!registry.retire_missing_source(
        project,
        observed.project.fencing_generation,
        observed.configuration_epoch
    )?);
    let observed = registry.watch(project)?;
    assert!(!registry.retire_missing_source(
        project,
        observed.project.fencing_generation + 1,
        observed.configuration_epoch
    )?);
    assert!(registry.retire_missing_source(
        project,
        observed.project.fencing_generation,
        observed.configuration_epoch
    )?);
    assert!(!registry.is_registered(project)?);
    assert!(registry.retained_project(project)?.paused);
    assert!(!registry.connection.query_row(
        "SELECT enabled FROM service_watch WHERE project=?1",
        [project.to_string()],
        |row| row.get::<_, bool>(0)
    )?);
    for id in [running.id, queued.id] {
        assert_eq!(registry.job(id)?.outcome, Some(JobOutcome::Canceled));
    }
    assert!(registry.is_registered(other.binding)?);
    assert_eq!(
        registry.job(sibling.id)?.state,
        airk_core::service::JobState::Pending
    );
    assert_eq!(
        registry.retained_project(project)?.registration,
        registration
    );
    assert!(!registry.retire_missing_source(
        project,
        observed.project.fencing_generation,
        observed.configuration_epoch
    )?);
    drop(registry);
    let mut registry = ServiceRegistry::open(&control, nonce(1))?;
    assert!(!registry.is_registered(project)?);
    assert!(
        registry.register(&registration).is_err(),
        "full removal must finish before re-registration"
    );
    drop(lease);
    assert!(registry.purge_removed_project_turn(project)?);
    assert!(registry.project_was_removed(project)?);
    assert!(registry.retained_project(project).is_err());
    assert!(registry.job(running.id).is_err());
    assert!(registry.is_registered(other.binding)?);
    registry.register(&registration)?;
    assert!(!registry.retire_missing_source(
        project,
        observed.project.fencing_generation,
        observed.configuration_epoch
    )?);
    assert!(registry.is_registered(project)?);
    Ok(())
}

#[test]
fn completed_removal_never_reuses_an_unadmitted_registration_epoch() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let control = base.join("control");
    let source = base.join("source");
    let data = base.join("data");
    for directory in [&control, &source, &data] {
        std::fs::create_dir(directory)?;
    }
    let mut registry = ServiceRegistry::open(&control, nonce(1))?;
    let project = ProjectRegistration::new(
        source.to_str().unwrap().into(),
        data.to_str().unwrap().into(),
        "epoch".into(),
    )?;
    registry.register(&project)?;
    let old = registry.watch(project.binding)?;
    assert!(registry.retire_missing_source(
        project.binding,
        old.project.fencing_generation,
        old.configuration_epoch
    )?);
    assert!(registry.purge_removed_project_turn(project.binding)?);
    registry.register(&project)?;
    assert!(!registry.retire_missing_source(
        project.binding,
        old.project.fencing_generation,
        old.configuration_epoch
    )?);
    assert!(registry.is_registered(project.binding)?);
    Ok(())
}

/// The state that Admin reads as a stop (`packages/admin/test/watchStopped.json`)
/// is the one this write leaves, whatever reason was stored before. It keeps
/// the last completed check, and the undated reset at a start is another state.
#[test]
fn a_stop_is_dated_replaces_the_reason_and_keeps_the_last_check() -> Result<()> {
    let fixture: serde_json::Value = serde_json::from_slice(&std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/admin/test/watchStopped.json"),
    )?)?;
    let time = |key: &str| fixture[key].as_u64().context(key.to_owned());
    let (stopped_ms, checked_ms) = (time("observed_unix_ms")?, time("last_reconciled_unix_ms")?);
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(92))?;
    let [watched, unwatched] = ["watched", "unwatched"]
        .map(|name| ProjectRegistration::new(format!("/{name}"), "/derived".into(), name.into()));
    let (watched, unwatched) = (watched?, unwatched?);
    registry.register(&watched)?;
    registry.register(&unwatched)?;
    registry.configure_watch(watched.binding, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), watched.binding)?;
    registry.admit_worker(&mut lease)?;
    registry.record_watch_roots(&lease, &[])?;
    registry.connection.execute(
        "UPDATE service_watch SET failure='metadata_unavailable',last_reconciled_ms=?1 WHERE project=?2",
        params![i64::try_from(checked_ms)?, watched.binding.to_string()],
    )?;
    let unwatched_before = serde_json::to_value(registry.watch(unwatched.binding)?.observation)?;

    registry.reset_native_watch_observations()?;
    let reset = registry.watch(watched.binding)?.observation;
    assert_eq!(reset.backend, WatchBackend::PeriodicFallback);
    assert_eq!(reset.observed_unix_ms, None);

    registry.record_native_watch_stopped(None, stopped_ms)?;
    let stopped = serde_json::to_value(registry.watch(watched.binding)?.observation)?;
    for (key, value) in fixture.as_object().context("fixture object")? {
        assert_eq!(&stopped[key], value, "{key}");
    }
    assert_eq!(
        serde_json::to_value(registry.watch(unwatched.binding)?.observation)?,
        unwatched_before
    );

    // A folder enabled after the stop records it on its own, with the same time.
    registry.configure_watch(unwatched.binding, true)?;
    registry.record_native_watch_stopped(Some(unwatched.binding), stopped_ms)?;
    let late = registry.watch(unwatched.binding)?.observation;
    assert_eq!(late.backend, WatchBackend::Disabled);
    assert_eq!(late.observed_unix_ms, Some(stopped_ms));
    Ok(())
}

/// #19 backoff schedule over 24 simulated hours:
/// - In-use files back off 15s, 30s, 60s, 120s, 300s (cap 5 min) without
///   raising `requested_revision` or hitting SQLite CHECK limits, and a folder
///   without native watching sees a change within 5 minutes (Review Test 5).
/// - Constant failures with a change event every second obey the growing
///   change cooldown (30s for steps 1-3, 60s, 120s, 300s cap) and switching
///   between `failure` and `in_use` keeps the step (Review Test 4).
/// - Size-limit failures get no quick attempts: 1h on change, 24h idle.
#[test]
fn in_use_failure_and_size_limit_backoff_over_24_hours() -> Result<()> {
    use crate::service::registry::recovery::SourceBackoffKind;
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let registration = ProjectRegistration::new("/held".into(), "/derived".into(), "held".into())?;
    let project = registration.binding;
    registry.register(&registration)?;
    registry.configure_watch(project, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    let epoch = registry.watch(project)?.configuration_epoch;

    // 1. 24 simulated hours with one held file, no folder events.
    let base_ms: u64 = 1_700_000_000_000;
    let day_ms: u64 = 86_400_000;
    registry.source_changed(project, epoch)?;
    let initial_requested = registry.watch(project)?.observation.requested_revision;
    let mut now = base_ms;
    let mut intervals = Vec::new();
    let mut attempts = 0u64;
    let mut last_end: Option<u64> = None;
    let mut key_seq = 1u64;
    while now <= base_ms + day_ms {
        let due = registry.due_source_projects(None, now, 32)?;
        if let Some((_, rev)) = due.first().copied() {
            if let Some(prev) = last_end {
                intervals.push(now - prev);
            }
            let job = registry.enqueue_source_reconcile(
                project,
                nonce(2),
                Incarnation::from_bytes([
                    0x10,
                    (key_seq >> 24) as u8,
                    (key_seq >> 16) as u8,
                    (key_seq >> 8) as u8,
                    key_seq as u8,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    1,
                ]),
                rev,
                now,
            )?;
            key_seq += 1;
            registry.claim_job_id(&lease, job.id)?.context("claim")?;
            let end = now + 50;
            registry.complete_job_with_source_observation_at(
                &lease,
                job.id,
                JobOutcome::Succeeded { revision: None },
                end,
                true,
                None,
                (None, None),
            )?;
            attempts += 1;
            last_end = Some(end);
            // `requested_revision` must NOT be raised by a held-file pass!
            assert_eq!(
                registry.watch(project)?.observation.requested_revision,
                initial_requested
            );
            assert_eq!(
                registry.watch(project)?.observation.completed_revision,
                initial_requested
            );
            let (backoff, next_ms) = registry
                .source_backoff(project)?
                .context("in_use backoff")?;
            assert_eq!(backoff.kind, SourceBackoffKind::InUse);
            now = next_ms;
        } else {
            break;
        }
    }
    assert_eq!(
        &intervals[..6],
        &[15_000, 30_000, 60_000, 120_000, 300_000, 300_000]
    );
    assert!(
        intervals.iter().all(|gap| *gap <= 300_000),
        "held file interval must cap at 5 minutes (Review Test 5)"
    );
    assert!(
        (285..=295).contains(&attempts),
        "24h held attempts={attempts}"
    );

    // Clear on clean pass.
    let due = registry.due_source_projects(None, now, 32)?;
    assert_eq!(due.len(), 1);
    let clean = registry.enqueue_source_reconcile(project, nonce(2), nonce(88), due[0].1, now)?;
    registry.claim_job_id(&lease, clean.id)?.context("claim")?;
    registry.complete_job_with_source_observation_at(
        &lease,
        clean.id,
        JobOutcome::Succeeded { revision: None },
        now + 10,
        false,
        None,
        (None, None),
    )?;
    assert_eq!(registry.source_backoff(project)?, None);

    // 2. 24 simulated hours with constant failures and a change event every second (Review Test 4).
    let start2 = base_ms + 2 * day_ms;
    let mut now2 = start2;
    let mut fail_attempts = 0u64;
    let mut fail_intervals = Vec::new();
    let mut last_fail_end: Option<u64> = None;
    let mut seq = 1u64;
    registry.source_event(project, epoch, nonce(3), seq)?;
    seq += 1;
    while now2 <= start2 + day_ms {
        let due = registry.due_source_projects(None, now2, 32)?;
        if let Some((_, rev)) = due.first().copied() {
            if let Some(prev) = last_fail_end {
                fail_intervals.push(now2 - prev);
            }
            let job = registry.enqueue_source_reconcile(
                project,
                nonce(2),
                Incarnation::from_bytes([
                    0x20,
                    (key_seq >> 24) as u8,
                    (key_seq >> 16) as u8,
                    (key_seq >> 8) as u8,
                    key_seq as u8,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    2,
                ]),
                rev,
                now2,
            )?;
            key_seq += 1;
            registry.claim_job_id(&lease, job.id)?.context("claim")?;
            let end = now2 + 10;
            registry.complete_job_at(
                &lease,
                job.id,
                JobOutcome::Failed {
                    code: "project_operation_failed".into(),
                },
                end,
            )?;
            fail_attempts += 1;
            last_fail_end = Some(end);
            // Simulate continuous folder events every second after the attempt.
            registry.source_event(project, epoch, nonce(3), seq)?;
            seq += 1;
            let (backoff, next_ms) = registry.source_backoff(project)?.context("backoff")?;
            assert_eq!(backoff.step as u64, fail_attempts.min(7));
            now2 = next_ms;
        } else {
            break;
        }
    }
    assert_eq!(
        &fail_intervals[..7],
        &[10_000, 20_000, 30_000, 60_000, 120_000, 300_000, 300_000]
    );
    assert!(
        (285..=300).contains(&fail_attempts),
        "24h constant-event failure attempts={fail_attempts}"
    );

    // 2b. Alternating failure and in_use preserves step (never resets to step 1).
    for turn in 0..4u8 {
        let rev = registry.due_source_projects(None, now2, 32)?[0].1;
        let job = registry.enqueue_source_reconcile(
            project,
            nonce(2),
            Incarnation::from_bytes([0x25, turn, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]),
            rev,
            now2,
        )?;
        registry.claim_job_id(&lease, job.id)?.context("claim")?;
        let end = now2 + 10;
        if turn % 2 == 0 {
            registry.complete_job_with_source_observation_at(
                &lease,
                job.id,
                JobOutcome::Succeeded { revision: None },
                end,
                true,
                None,
                (None, None),
            )?;
        } else {
            registry.complete_job_at(
                &lease,
                job.id,
                JobOutcome::Failed {
                    code: "project_operation_failed".into(),
                },
                end,
            )?;
        }
        let (backoff, next_ms) = registry.source_backoff(project)?.context("alt backoff")?;
        assert_eq!(
            backoff.step, 7,
            "switching failure <-> in_use must keep step"
        );
        if turn % 2 == 0 {
            assert_eq!(backoff.kind, SourceBackoffKind::InUse);
            assert_eq!(next_ms, end + 300_000);
        } else {
            assert_eq!(backoff.kind, SourceBackoffKind::Failure);
            assert_eq!(next_ms, end + 1_800_000);
            // A folder change still sees the step-7 5-minute cooldown, not 30s!
            registry.source_event(project, epoch, nonce(3), seq)?;
            seq += 1;
            let (_, clamped_ms) = registry.source_backoff(project)?.context("clamped")?;
            assert_eq!(clamped_ms, end + 300_000);
            now2 = clamped_ms;
            continue;
        }
        now2 = next_ms;
    }

    // 3. Size-limit failure: native folder waits 24h idle / 1h on change, manual resets.
    let reg2 = ProjectRegistration::new("/huge".into(), "/derived2".into(), "huge".into())?;
    let p2 = reg2.binding;
    registry.register(&reg2)?;
    registry.configure_watch(p2, true)?;
    let mut lease2 = ProjectLease::acquire(owner.path(), p2)?;
    registry.admit_worker(&mut lease2)?;
    registry.record_watch_roots(&lease2, &[])?;
    let ep2 = registry.watch(p2)?.configuration_epoch;
    registry.record_watch_observation(p2, ep2, 1, WatchBackend::Native, None, base_ms)?;
    registry.source_changed(p2, ep2)?;
    let due2 = registry.due_source_projects(None, base_ms, 32)?;
    let rev2 = due2.iter().find(|(p, _)| *p == p2).context("p2 due")?.1;
    let j_size = registry.enqueue_source_reconcile(p2, nonce(2), nonce(41), rev2, base_ms)?;
    registry
        .claim_job_id(&lease2, j_size.id)?
        .context("claim")?;
    registry.complete_job_at(
        &lease2,
        j_size.id,
        JobOutcome::Failed {
            code: "index_scan_sources_source_byte_limit_exceeded".into(),
        },
        base_ms + 100,
    )?;
    let (b_size, b_size_next) = registry.source_backoff(p2)?.context("size backoff")?;
    assert_eq!(b_size.kind, SourceBackoffKind::SizeLimit);
    assert_eq!(b_size_next, base_ms + 100 + 86_400_000);
    // Folder change clamps size-limit wait to 1 hour, not 30 seconds.
    registry.source_event(p2, ep2, nonce(5), 1)?;
    let (_, b_size_ev_next) = registry.source_backoff(p2)?.context("size backoff ev")?;
    assert_eq!(b_size_ev_next, base_ms + 100 + 3_600_000);
    assert!(
        !registry
            .due_source_projects(None, base_ms + 100 + 3_599_999, 32)?
            .iter()
            .any(|(p, _)| *p == p2)
    );
    assert!(
        registry
            .due_source_projects(None, base_ms + 100 + 3_600_000, 32)?
            .iter()
            .any(|(p, _)| *p == p2)
    );
    // Manual refresh resets size-limit backoff immediately.
    let manual = registry.enqueue_internal(p2, nonce(2), JobKind::Index, nonce(42))?;
    assert_eq!(registry.source_backoff(p2)?, None);
    registry.cancel_pending(manual.id)?;

    // 4. F7-B2-14: size-limit failure in a periodic_fallback folder (no native
    // change notifications) uses the 1-hour wait immediately.
    let reg3 = ProjectRegistration::new("/huge_fb".into(), "/derived3".into(), "huge_fb".into())?;
    let p3 = reg3.binding;
    registry.register(&reg3)?;
    registry.configure_watch(p3, true)?;
    let mut lease3 = ProjectLease::acquire(owner.path(), p3)?;
    registry.admit_worker(&mut lease3)?;
    let ep3 = registry.watch(p3)?.configuration_epoch;
    registry.source_changed(p3, ep3)?;
    let rev3 = registry
        .due_source_projects(None, base_ms, 32)?
        .into_iter()
        .find(|(p, _)| *p == p3)
        .context("p3 due")?
        .1;
    let j_size3 = registry.enqueue_source_reconcile(p3, nonce(2), nonce(43), rev3, base_ms)?;
    registry
        .claim_job_id(&lease3, j_size3.id)?
        .context("claim")?;
    registry.complete_job_at(
        &lease3,
        j_size3.id,
        JobOutcome::Failed {
            code: "index_scan_sources_source_byte_limit_exceeded".into(),
        },
        base_ms + 200,
    )?;
    let (b_size3, b_size3_next) = registry.source_backoff(p3)?.context("size3 backoff")?;
    assert_eq!(b_size3.kind, SourceBackoffKind::SizeLimit);
    assert_eq!(b_size3_next, base_ms + 200 + 3_600_000);
    assert!(
        !registry
            .due_source_projects(None, base_ms + 200 + 3_599_999, 32)?
            .iter()
            .any(|(p, _)| *p == p3)
    );
    assert!(
        registry
            .due_source_projects(None, base_ms + 200 + 3_600_000, 32)?
            .iter()
            .any(|(p, _)| *p == p3)
    );
    Ok(())
}

/// Review Test 3, crash recovery, restart survival, clock rollback, pause/cancel/watch-off,
/// Recover preserving backoff, and multi-folder isolation.
#[test]
fn backoff_change_during_scan_crash_clock_rollback_and_controls() -> Result<()> {
    use crate::service::registry::CommittedScan;
    use airk_core::{
        identity::RevisionToken,
        index_freshness::{RECONCILIATION_VERSION, Reconciliation, RefreshAttempt},
    };
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let reg_a = ProjectRegistration::new("/a".into(), "/da".into(), "a".into())?;
    let reg_b = ProjectRegistration::new("/b".into(), "/db".into(), "b".into())?;
    let (pa, pb) = (reg_a.binding, reg_b.binding);
    registry.register(&reg_a)?;
    registry.register(&reg_b)?;
    registry.configure_watch(pa, true)?;
    registry.configure_watch(pb, true)?;
    let mut lease_a = ProjectLease::acquire(owner.path(), pa)?;
    registry.admit_worker(&mut lease_a)?;
    let mut lease_b = ProjectLease::acquire(owner.path(), pb)?;
    registry.admit_worker(&mut lease_b)?;
    let ep_a = registry.watch(pa)?.configuration_epoch;
    let ep_b = registry.watch(pb)?.configuration_epoch;

    let base: u64 = 1_700_000_000_000;
    // 1. Review Test 3 (success with held file + change arriving during scan):
    // Advance step to 5 (normal idle wait would be 300s), then fire an event mid-scan.
    registry.source_changed(pa, ep_a)?;
    let mut now = base;
    for i in 1..=5u8 {
        let rev = registry
            .due_source_projects(None, now, 32)?
            .into_iter()
            .find(|(p, _)| *p == pa)
            .context("pa due")?
            .1;
        let j = registry.enqueue_source_reconcile(pa, nonce(2), nonce(10 + i), rev, now)?;
        registry.claim_job_id(&lease_a, j.id)?.context("claim")?;
        if i == 5 {
            // Change arrives WHILE scan 5 is running!
            registry.source_event(pa, ep_a, nonce(7), 1)?;
        }
        registry.complete_job_with_source_observation_at(
            &lease_a,
            j.id,
            JobOutcome::Succeeded { revision: None },
            now + 50,
            true,
            None,
            (None, None),
        )?;
        let (_, next_ms) = registry.source_backoff(pa)?.context("backoff")?;
        if i == 5 {
            // Short change cooldown (15s for in_use), NOT 300s!
            assert_eq!(next_ms, now + 50 + 15_000);
        }
        now = next_ms;
    }

    // 2. Review Test 3 (crash after publication with held files + change during scan):
    let rev = registry
        .due_source_projects(None, now, 32)?
        .into_iter()
        .find(|(p, _)| *p == pa)
        .context("pa due before crash")?
        .1;
    let crashed = registry.enqueue_source_reconcile(pa, nonce(2), nonce(30), rev, now)?;
    registry
        .claim_job_id(&lease_a, crashed.id)?
        .context("claim")?;
    registry.source_event(pa, ep_a, nonce(7), 2)?;
    drop(lease_a);
    drop(registry);
    let mut registry = ServiceRegistry::open(owner.path(), nonce(9))?;
    let mut lease_a = ProjectLease::acquire(owner.path(), pa)?;
    registry.admit_worker(&mut lease_a)?;
    let check = Reconciliation {
        version: RECONCILIATION_VERSION,
        publication: RevisionToken {
            incarnation: nonce(44),
            generation: 2,
            revision: Sha256Digest::from_bytes([44; 32]),
        },
        sources: Sha256Digest::from_bytes([45; 32]),
        roots: None,
        watch: None,
        refresh: Some(RefreshAttempt {
            job_id: crashed.id,
            attempt: 1,
        }),
        started_unix_ms: now,
        completed_unix_ms: now + 80,
        in_use_files: 1,
    };
    let finished = crate::current::plain::FinishedScan {
        check,
        source_policy: None,
    };
    registry.recover_committed_jobs(&lease_a, None, CommittedScan::Read(Some(&finished)))?;
    let (b_crash, b_crash_next) = registry.source_backoff(pa)?.context("crash backoff")?;
    assert_eq!(b_crash.step, 6);
    assert_eq!(b_crash_next, now + 80 + 15_000);

    // 3. Repeated restarts within one interval do not make project due early.
    for r in 0..3u8 {
        drop(lease_a);
        drop(registry);
        registry = ServiceRegistry::open(owner.path(), nonce(50 + r))?;
        lease_a = ProjectLease::acquire(owner.path(), pa)?;
        registry.admit_worker(&mut lease_a)?;
        assert!(
            !registry
                .due_source_projects(None, now + 80 + 5_000, 32)?
                .iter()
                .any(|(p, _)| *p == pa)
        );
    }

    // 4. Clock set back 1 day does not delay past per-kind max (5m for InUse).
    assert!(
        registry
            .due_source_projects(None, now - 86_400_000, 32)?
            .iter()
            .any(|(p, _)| *p == pa)
    );

    // 5. Recover job preserves backoff step.
    let rec_job = registry.enqueue_internal(pa, nonce(2), JobKind::Recover, nonce(61))?;
    registry
        .claim_job_id(&lease_a, rec_job.id)?
        .context("claim")?;
    registry.complete_job_at(
        &lease_a,
        rec_job.id,
        JobOutcome::Succeeded { revision: None },
        now + 90,
    )?;
    assert_eq!(registry.source_backoff(pa)?.map(|(b, _)| b.step), Some(6));

    // 6. Pause, watch off, and cancel stop automatic retries even when timer is due.
    let due_time = b_crash_next;
    registry.pause(pa, true)?;
    assert!(
        !registry
            .due_source_projects(None, due_time, 32)?
            .iter()
            .any(|(p, _)| *p == pa)
    );
    registry.pause(pa, false)?;
    registry.configure_watch(pa, false)?;
    assert!(
        !registry
            .due_source_projects(None, due_time, 32)?
            .iter()
            .any(|(p, _)| *p == pa)
    );
    registry.configure_watch(pa, true)?;
    registry.record_watch_roots(&lease_a, &[])?;
    let ep_a_after_toggle = registry.watch(pa)?.configuration_epoch;
    registry.record_watch_observation(
        pa,
        ep_a_after_toggle,
        1,
        WatchBackend::Native,
        None,
        due_time,
    )?;
    let cancel_rev = registry
        .due_source_projects(None, due_time, 32)?
        .into_iter()
        .find(|(p, _)| *p == pa)
        .context("due before cancel")?
        .1;
    let cjob = registry.enqueue_source_reconcile(pa, nonce(2), nonce(62), cancel_rev, due_time)?;
    registry.cancel_pending(cjob.id)?;
    assert!(
        registry.watch(pa)?.observation.automatic_retry_canceled,
        "canceled held retry at equal revisions must report automatic_retry_canceled"
    );
    // A4 / F7-B2-13: on a native folder, periodic poll (source_changed) must NOT clear cancel!
    registry.source_changed(pa, ep_a_after_toggle)?;
    assert!(registry.watch(pa)?.observation.automatic_retry_canceled);
    assert!(
        !registry
            .due_source_projects(None, due_time + 600_000, 32)?
            .iter()
            .any(|(p, _)| *p == pa),
        "canceled job on a native folder must block retries even after source_changed poll"
    );

    // 7. Multi-folder isolation: folder B becomes due immediately when changed while A is waiting.
    registry.source_changed(pb, ep_b)?;
    assert!(
        registry
            .due_source_projects(None, due_time, 32)?
            .iter()
            .any(|(p, _)| *p == pb)
    );
    Ok(())
}

/// The first scan of a folder, or the first after a manual refresh, has no
/// stored wait yet. The time for the periodic scan can come before it starts or
/// while it runs. Only a notice from the folder is a change.
#[test]
fn a_periodic_scan_that_is_due_during_the_first_scan_is_no_change() -> Result<()> {
    const NOW: u64 = 1_700_000_000_000;
    const SIZE: &str = "index_scan_sources_source_byte_limit_exceeded";
    const OTHER: &str = "project_operation_failed";
    let day = 86_400_000;
    let hour = 3_600_000;
    let native = WatchBackend::Native;
    let fallback = WatchBackend::PeriodicFallback;
    // What the scan ends with (none: a file was in use), what happens during it,
    // and the wait until the next automatic scan.
    for (backend, failure, notice, wait) in [
        (native, Some(SIZE), false, day),
        (native, Some(SIZE), true, hour),
        // Without notices from the system, a change cannot be told.
        (fallback, Some(SIZE), false, hour),
        (native, Some(OTHER), false, 10_000),
        (native, Some(OTHER), true, 10_000),
        (fallback, Some(OTHER), false, 10_000),
        (native, None, false, 15_000),
        (native, None, true, 15_000),
        (fallback, None, false, 15_000),
    ] {
        for manual in [false, true] {
            let case = format!("{backend:?} {failure:?} notice {notice} manual {manual}");
            let owner = tempfile::tempdir()?;
            let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
            let folder = ProjectRegistration::new("/f".into(), "/df".into(), "f".into())?;
            let project = folder.binding;
            registry.register(&folder)?;
            registry.configure_watch(project, true)?;
            let mut lease = ProjectLease::acquire(owner.path(), project)?;
            registry.admit_worker(&mut lease)?;
            registry.record_watch_roots(&lease, &[])?;
            let epoch = registry.watch(project)?.configuration_epoch;
            if backend == native {
                registry.record_watch_observation(project, epoch, 1, native, None, NOW)?;
            }
            let wanted = registry.watch(project)?.observation.requested_revision;

            let scan = if manual {
                registry.enqueue_internal(project, nonce(2), JobKind::Index, nonce(3))?
            } else {
                registry.enqueue_source_reconcile(project, nonce(2), nonce(3), wanted, NOW)?
            };
            assert!(!registry.source_changed(project, epoch)?, "{case}: waits");
            registry
                .claim_job_id(&lease, scan.id)?
                .context("the scan did not start")?;
            assert!(!registry.source_changed(project, epoch)?, "{case}: runs");
            if notice {
                registry.source_event(project, epoch, nonce(4), 1)?;
                assert!(!registry.source_changed(project, epoch)?, "{case}: noticed");
            }
            let end = NOW + 400_000;
            match failure {
                Some(code) => {
                    let code = code.into();
                    registry.complete_job_at(&lease, scan.id, JobOutcome::Failed { code }, end)?;
                }
                None => {
                    registry.complete_job_with_source_observation_at(
                        &lease,
                        scan.id,
                        JobOutcome::Succeeded { revision: None },
                        end,
                        true,
                        None,
                        (None, None),
                    )?;
                }
            }

            // Now the request is settled: the stored wait asks for the next scan.
            assert!(registry.source_changed(project, epoch)?, "{case}: ended");
            let (_, next) = registry.source_backoff(project)?.context("no wait")?;
            assert_eq!(next - end, wait, "{case}");
            let observed = registry.watch(project)?.observation;
            assert_eq!(
                observed.requested_revision,
                wanted + u64::from(notice),
                "{case}"
            );
            // Status names the files in use, not a change that nobody made.
            let seen = if failure.is_none() { wanted } else { 0 };
            assert_eq!(observed.completed_revision, seen, "{case}");
            assert!(registry.due_source_projects(None, next - 1, 32)?.is_empty());
            assert_eq!(registry.due_source_projects(None, next, 32)?.len(), 1);
        }
    }
    Ok(())
}

/// What the timer asked for during a scan is not lost, and a scan that the user
/// canceled before it began stays canceled in a folder with native notices.
#[test]
fn a_periodic_scan_is_asked_for_again_when_the_scan_has_ended() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let folder = ProjectRegistration::new("/f".into(), "/df".into(), "f".into())?;
    let project = folder.binding;
    registry.register(&folder)?;
    registry.configure_watch(project, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), project)?;
    registry.admit_worker(&mut lease)?;
    registry.record_watch_roots(&lease, &[])?;
    let epoch = registry.watch(project)?.configuration_epoch;
    registry.record_watch_observation(project, epoch, 1, WatchBackend::Native, None, 1000)?;

    let scan = registry.enqueue_source_reconcile(project, nonce(2), nonce(3), 2, 1000)?;
    registry
        .claim_job_id(&lease, scan.id)?
        .context("the scan did not start")?;
    assert!(!registry.source_changed(project, epoch)?);
    let done = JobOutcome::Succeeded { revision: None };
    registry.complete_job_at(&lease, scan.id, done, 2000)?;
    assert!(registry.due_source_projects(None, 3000, 32)?.is_empty());
    assert!(registry.source_changed(project, epoch)?);
    assert_eq!(
        registry.due_source_projects(None, 3000, 32)?,
        [(project, 3)]
    );

    let canceled = registry.enqueue_source_reconcile(project, nonce(2), nonce(4), 3, 3000)?;
    assert!(!registry.source_changed(project, epoch)?);
    registry.cancel_pending(canceled.id)?;
    assert!(registry.source_changed(project, epoch)?);
    let observed = registry.watch(project)?.observation;
    assert!(observed.automatic_retry_canceled);
    assert_eq!(observed.requested_revision, 3);
    assert!(registry.due_source_projects(None, 900_000, 32)?.is_empty());
    Ok(())
}

/// A4 part 1: periodic poll (`source_changed`) arriving during pass 5 MUST NOT
/// shorten the 300s idle wait to 15s (unlike a real `source_event`).
#[test]
fn periodic_poll_during_held_scan_keeps_full_idle_wait_and_native_cancel_stays_canceled()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let reg = ProjectRegistration::new("/p".into(), "/dp".into(), "p".into())?;
    let p = reg.binding;
    registry.register(&reg)?;
    registry.configure_watch(p, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), p)?;
    registry.admit_worker(&mut lease)?;
    registry.record_watch_roots(&lease, &[])?;
    let ep = registry.watch(p)?.configuration_epoch;
    registry.record_watch_observation(p, ep, 1, WatchBackend::Native, None, 1000)?;

    // Native canceled retry without backoff stays canceled across periodic `source_changed`.
    let rev0 = registry.due_source_projects(None, 1_000, 32)?[0].1;
    let c0 = registry.enqueue_source_reconcile(p, nonce(2), nonce(9), rev0, 1_000)?;
    registry.cancel_pending(c0.id)?;
    assert!(registry.watch(p)?.observation.automatic_retry_canceled);
    registry.source_changed(p, ep)?;
    assert!(registry.watch(p)?.observation.automatic_retry_canceled);
    assert!(registry.due_source_projects(None, 900_000, 32)?.is_empty());

    // A real `source_event` resumes it.
    registry.source_event(p, ep, nonce(7), 1)?;
    let mut now: u64 = 1_700_000_000_000;
    for i in 1..=5u8 {
        let rev = registry.due_source_projects(None, now, 32)?[0].1;
        let j = registry.enqueue_source_reconcile(p, nonce(2), nonce(10 + i), rev, now)?;
        registry.claim_job_id(&lease, j.id)?.context("claim")?;
        if i == 5 {
            // Periodic poll arrives while scan 5 is running — must NOT count as a real change!
            registry.source_changed(p, ep)?;
        }
        registry.complete_job_with_source_observation_at(
            &lease,
            j.id,
            JobOutcome::Succeeded { revision: None },
            now + 50,
            true,
            None,
            (None, None),
        )?;
        let (_, next_ms) = registry.source_backoff(p)?.context("backoff")?;
        if i == 5 {
            assert_eq!(
                next_ms,
                now + 50 + 300_000,
                "periodic poll during pass 5 must keep full 300s idle wait"
            );
        }
        now = next_ms;
    }

    // F7-B2-13 (native half): canceled retry with active backoff stays canceled
    // across periodic `source_changed` and is never due even past `next_ms`.
    let rev_native = registry.due_source_projects(None, now, 32)?[0].1;
    let c_native = registry.enqueue_source_reconcile(p, nonce(2), nonce(19), rev_native, now)?;
    registry.cancel_pending(c_native.id)?;
    assert!(registry.watch(p)?.observation.automatic_retry_canceled);
    registry.source_changed(p, ep)?;
    assert!(registry.watch(p)?.observation.automatic_retry_canceled);
    assert!(
        registry
            .due_source_projects(None, now + 86_400_000, 32)?
            .is_empty(),
        "F7-B2-13: native folder cancel must survive periodic source_changed"
    );

    // F7-B2-13 (periodic_fallback half): in a folder really in `periodic_fallback`,
    // a periodic poll meeting a backoff row and a canceled retry raises `requested`
    // by 1 and clears the cancel block while leaving both `next_ms` waits intact:
    // not due before `next_ms`, due at `next_ms`.
    let fb_reg = ProjectRegistration::new("/fb".into(), "/dfb".into(), "fb".into())?;
    let fb = fb_reg.binding;
    registry.register(&fb_reg)?;
    registry.configure_watch(fb, true)?;
    let mut fb_lease = ProjectLease::acquire(owner.path(), fb)?;
    registry.admit_worker(&mut fb_lease)?;
    let fb_ep = registry.watch(fb)?.configuration_epoch;
    assert_eq!(
        registry.watch(fb)?.observation.backend,
        WatchBackend::PeriodicFallback
    );
    let fb_now: u64 = 1_700_001_000_000;
    let fb_rev1 = registry
        .due_source_projects(None, fb_now, 32)?
        .into_iter()
        .find(|(id, _)| *id == fb)
        .context("fb due 1")?
        .1;
    let fb_j1 = registry.enqueue_source_reconcile(fb, nonce(2), nonce(21), fb_rev1, fb_now)?;
    registry
        .claim_job_id(&fb_lease, fb_j1.id)?
        .context("claim fb 1")?;
    registry.complete_job_with_source_observation_at(
        &fb_lease,
        fb_j1.id,
        JobOutcome::Succeeded { revision: None },
        fb_now + 50,
        true,
        None,
        (None, None),
    )?;
    let (_, fb_next_ms) = registry.source_backoff(fb)?.context("fb backoff 1")?;
    assert_eq!(fb_next_ms, fb_now + 50 + 15_000);
    let fb_due_rev = registry
        .due_source_projects(None, fb_next_ms, 32)?
        .into_iter()
        .find(|(id, _)| *id == fb)
        .context("fb due 2")?
        .1;
    let fb_c =
        registry.enqueue_source_reconcile(fb, nonce(2), nonce(22), fb_due_rev, fb_next_ms)?;
    registry.cancel_pending(fb_c.id)?;
    assert!(registry.watch(fb)?.observation.automatic_retry_canceled);
    let wait_until = fb_next_ms + 120_000;
    registry.connection.execute(
        "UPDATE service_watch SET next_ms=?1 WHERE project=?2",
        params![i64::try_from(wait_until)?, fb.to_string()],
    )?;
    registry.connection.execute(
        "UPDATE service_recovery_budget SET next_ms=?1 WHERE scope=?2",
        params![
            i64::try_from(wait_until)?,
            crate::service::registry::recovery::source_backoff_scope(fb)
        ],
    )?;
    let req_before = registry.watch(fb)?.observation.requested_revision;
    registry.source_changed(fb, fb_ep)?;
    let obs_after = registry.watch(fb)?.observation;
    assert_eq!(obs_after.requested_revision, req_before + 1);
    assert!(
        !obs_after.automatic_retry_canceled,
        "F7-B2-13: periodic_fallback poll must clear canceled block"
    );
    let (_, preserved_backoff_next) = registry.source_backoff(fb)?.context("preserved backoff")?;
    assert_eq!(preserved_backoff_next, wait_until);
    let preserved_watch_next: i64 = registry.connection.query_row(
        "SELECT next_ms FROM service_watch WHERE project=?1",
        [fb.to_string()],
        |row| row.get(0),
    )?;
    assert_eq!(preserved_watch_next as u64, wait_until);
    assert!(
        !registry
            .due_source_projects(None, wait_until - 1, 32)?
            .iter()
            .any(|(id, _)| *id == fb),
        "F7-B2-13: periodic_fallback must stay waiting until next_ms"
    );
    assert!(
        registry
            .due_source_projects(None, wait_until, 32)?
            .iter()
            .any(|(id, _)| *id == fb),
        "F7-B2-13: periodic_fallback must become due at next_ms"
    );
    Ok(())
}

/// A3 & F7B2-1: held pass followed by a terminal failure on the same revision
/// (without any folder event) stays due at its exact `next_ms` across reopen;
/// a refused rebuild (`source_file_in_use`) is followed by an automatic retry;
/// a full clean success removes `source_backoff:` so the folder is not scanned forever.
#[test]
fn held_pass_then_failure_and_refused_rebuild_stay_due_and_clean_success_clears_backoff()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(owner.path(), nonce(1))?;
    let reg = ProjectRegistration::new("/q".into(), "/dq".into(), "q".into())?;
    let p = reg.binding;
    registry.register(&reg)?;
    registry.configure_watch(p, true)?;
    let mut lease = ProjectLease::acquire(owner.path(), p)?;
    registry.admit_worker(&mut lease)?;

    let t0: u64 = 1_700_000_000_000;
    // Step 1: held pass succeeds, catching `indexed` up to `requested`.
    let rev1 = registry.due_source_projects(None, t0, 32)?[0].1;
    let j1 = registry.enqueue_source_reconcile(p, nonce(2), nonce(10), rev1, t0)?;
    registry.claim_job_id(&lease, j1.id)?.context("claim 1")?;
    registry.complete_job_with_source_observation_at(
        &lease,
        j1.id,
        JobOutcome::Succeeded { revision: None },
        t0 + 100,
        true,
        None,
        (None, None),
    )?;
    let w1 = registry.watch(p)?.observation;
    assert_eq!(w1.requested_revision, w1.completed_revision);
    let (_, next1) = registry.source_backoff(p)?.context("step 1")?;
    assert_eq!(next1, t0 + 100 + 15_000);

    // Step 2: automatic retry runs at `next1` with NO folder event and fails.
    let rev2 = registry.due_source_projects(None, next1, 32)?[0].1;
    let j2 = registry.enqueue_source_reconcile(p, nonce(2), nonce(11), rev2, next1)?;
    registry.claim_job_id(&lease, j2.id)?.context("claim 2")?;
    let fail_end = next1 + 50;
    registry.complete_job_at(
        &lease,
        j2.id,
        JobOutcome::Failed {
            code: "source_transient_failure".into(),
        },
        fail_end,
    )?;
    let (b2, next2) = registry.source_backoff(p)?.context("step 2")?;
    assert_eq!(
        b2.kind,
        crate::service::registry::recovery::SourceBackoffKind::Failure
    );
    assert_eq!(b2.step, 2);
    assert_eq!(next2, fail_end + 20_000);

    // Reopen registry: absent at 19,999ms, due at 20,000ms despite equal revisions!
    drop(lease);
    drop(registry);
    let mut registry = ServiceRegistry::open(owner.path(), nonce(3))?;
    let mut lease = ProjectLease::acquire(owner.path(), p)?;
    registry.admit_worker(&mut lease)?;
    assert!(
        registry
            .due_source_projects(None, fail_end + 19_999, 32)?
            .is_empty()
    );
    assert_eq!(
        registry.due_source_projects(None, fail_end + 20_000, 32)?,
        vec![(p, rev2)]
    );

    // Pause, watch off, and cancel still start nothing.
    registry.pause(p, true)?;
    assert!(
        registry
            .due_source_projects(None, fail_end + 20_000, 32)?
            .is_empty()
    );
    registry.pause(p, false)?;
    registry.configure_watch(p, false)?;
    assert!(
        registry
            .due_source_projects(None, fail_end + 20_000, 32)?
            .is_empty()
    );
    registry.configure_watch(p, true)?;

    // Refused rebuild (`source_file_in_use`) writes a backoff row and is followed
    // by an automatic retry at its `next_ms` even when `requested == indexed`!
    let rebuild = registry.enqueue_internal(p, nonce(3), JobKind::Rebuild, nonce(12))?;
    registry
        .claim_job_id(&lease, rebuild.id)?
        .context("claim rebuild")?;
    let rebuild_end = fail_end + 30_000;
    registry.complete_job_at(
        &lease,
        rebuild.id,
        JobOutcome::Failed {
            code: "source_file_in_use".into(),
        },
        rebuild_end,
    )?;
    let (b_rb, next_rb) = registry.source_backoff(p)?.context("rebuild backoff")?;
    assert_eq!(
        b_rb.kind,
        crate::service::registry::recovery::SourceBackoffKind::Failure
    );
    assert!(
        registry
            .due_source_projects(None, next_rb - 1, 32)?
            .is_empty()
    );
    let due_rb = registry.due_source_projects(None, next_rb, 32)?;
    assert_eq!(due_rb.len(), 1);
    assert_eq!(due_rb[0].0, p);

    // Clean full success without held files deletes `source_backoff:` so the folder
    // is NOT scanned forever.
    let j_clean =
        registry.enqueue_source_reconcile(p, nonce(3), nonce(13), due_rb[0].1, next_rb)?;
    registry
        .claim_job_id(&lease, j_clean.id)?
        .context("claim clean")?;
    registry.complete_job_with_source_observation_at(
        &lease,
        j_clean.id,
        JobOutcome::Succeeded { revision: None },
        next_rb + 100,
        false,
        None,
        (None, None),
    )?;
    assert_eq!(registry.source_backoff(p)?, None);
    assert!(
        registry
            .due_source_projects(None, next_rb + 86_400_000, 32)?
            .is_empty(),
        "clean full success must clear backoff so folder is not scanned forever"
    );
    Ok(())
}

/// Startup discards an unreadable wait, keeps its diagnosis, and starts a new
/// failure wait even when no native event is needed to make the folder due.
#[test]
fn damaged_source_wait_is_replaced_once_and_automatic_updates_resume() -> Result<()> {
    use crate::service::{ServiceLease, registry::recovery::SourceBackoffKind};
    use rusqlite::types::Value::{Blob, Integer, Text};

    let valid = r#"{"kind":"failure","step":3,"last_ms":50}"#;
    for (case, payload, next_ms) in [
        ("invalid JSON", Text("{not valid json".into()), Integer(100)),
        (
            "wrong shape",
            Text(r#"{"kind":"unknown","step":"bad"}"#.into()),
            Integer(100),
        ),
        (
            "unknown version field",
            Text(r#"{"version":1,"kind":"failure","step":1,"last_ms":50}"#.into()),
            Integer(100),
        ),
        ("BLOB", Blob(valid.as_bytes().to_vec()), Integer(100)),
        (
            "oversized text",
            Text(format!("{valid}{}", " ".repeat(128))),
            Integer(100),
        ),
        ("invalid deadline", Text(valid.into()), Text("abc".into())),
    ] {
        let owner = tempfile::tempdir()?;
        let service_lease = ServiceLease::acquire(owner.path())?;
        let mut registry = ServiceRegistry::open(owner.path(), nonce(99))?;
        let bad = ProjectRegistration::new("/bad".into(), "/dbad".into(), "bad".into())?;
        let good = ProjectRegistration::new("/good".into(), "/dgood".into(), "good".into())?;
        registry.register(&bad)?;
        registry.register(&good)?;
        registry.configure_watch(bad.binding, true)?;
        registry.configure_watch(good.binding, true)?;
        let mut worker = ProjectLease::acquire(owner.path(), bad.binding)?;
        registry.admit_worker(&mut worker)?;
        let indexed = registry.enqueue_source_reconcile(bad.binding, nonce(2), nonce(3), 1, 200)?;
        registry
            .claim_job_id(&worker, indexed.id)?
            .context("initial scan")?;
        registry.complete_job_at(
            &worker,
            indexed.id,
            JobOutcome::Succeeded { revision: None },
            201,
        )?;
        registry.connection.execute(
            "INSERT INTO service_recovery_budget VALUES(?1,?2,0,?3,50,0)",
            params![format!("source_backoff:{}", bad.binding), payload, next_ms],
        )?;

        let damaged =
            registry.record_service_instance_with_audit_diagnostics(&service_lease, nonce(99))?;
        assert_eq!(damaged.len(), 1, "{case}");
        assert_eq!(damaged[0].0, bad.binding.to_string());
        assert!(damaged[0].1.contains("source_backoff"));

        let (replacement, due) = registry
            .source_backoff(bad.binding)?
            .context("fresh wait")?;
        assert_eq!(
            (replacement.kind, replacement.step),
            (SourceBackoffKind::Failure, 1)
        );
        assert_ne!(replacement.last_ms, 50);
        assert_eq!(due, replacement.last_ms + 10_000);
        assert!(
            registry
                .record_service_instance_with_audit_diagnostics(&service_lease, nonce(98))?
                .is_empty()
        );
        assert_eq!(
            registry.source_backoff(bad.binding)?,
            Some((replacement, due))
        );
        let w = registry.watch(bad.binding)?.observation;
        assert_eq!(w.requested_revision, w.completed_revision);
        assert_eq!(
            registry.due_source_projects(None, due - 1, 32)?,
            [(good.binding, 1)]
        );
        let due_at_deadline = registry.due_source_projects(None, due, 32)?;
        assert!(due_at_deadline.contains(&(bad.binding, 1)));
        assert!(due_at_deadline.contains(&(good.binding, 1)));
        let retry = registry.enqueue_source_reconcile(bad.binding, nonce(2), nonce(4), 1, due)?;
        registry
            .claim_job_id(&worker, retry.id)?
            .context("automatic retry")?;
        registry.complete_job_at(
            &worker,
            retry.id,
            JobOutcome::Succeeded { revision: None },
            due + 1,
        )?;
        assert_eq!(registry.source_backoff(bad.binding)?, None);
    }
    Ok(())
}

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
    registry.source_changed(project, watched.configuration_epoch)?;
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
    assert!(
        registry
            .due_source_projects(None, 1_000_000, 32)?
            .is_empty()
    );
    drop(registry);
    let mut registry = ServiceRegistry::open(owner.path(), nonce(6))?;
    assert_eq!(registry.watch(project)?.observation.requested_revision, 3);
    assert_eq!(registry.watch(project)?.observation.completed_revision, 0);
    assert!(
        registry
            .due_source_projects(None, 1_000_000, 32)?
            .is_empty()
    );
    // A filesystem hint cannot replenish a project failure budget. A deliberate
    // manual request can still settle the desired revision without auto mode.
    registry.source_changed(project, epoch)?;
    assert!(
        registry
            .due_source_projects(None, 2_000_000, 32)?
            .is_empty()
    );
    assert!(
        registry
            .watch(project)?
            .observation
            .automatic_retries_exhausted
    );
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
    assert_eq!(registry.watch(project)?.observation.completed_revision, 4);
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
    let queued = registry.enqueue_internal(project, nonce(1), JobKind::Vectors, nonce(3))?;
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

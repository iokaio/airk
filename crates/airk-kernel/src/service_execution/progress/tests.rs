// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{ProjectRegistration, WorkerIdentity},
};
fn tracker(now: Instant) -> Result<Tracker, anyhow::Error> {
    let identity = WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([2; 16]),
        project: ProjectRegistration::new("/source".into(), "/derived".into(), "fixture".into())?
            .binding,
        fencing_generation: 1,
    };
    Ok(Tracker::new(
        &WorkAllowance {
            id: Incarnation::from_bytes([3; 16]),
            identity,
            job: Sha256Digest::from_bytes([4; 32]),
            extraction_threads: 1,
            inference_threads: 1,
            working_memory_bytes: 768 << 20,
            background_io_bytes_per_second: 8 << 20,
            ttl_ms: 300_000,
        },
        now,
    ))
}
#[test]
fn resource_wait_and_overlapping_pause_do_not_trigger_stall_or_invent_progress()
-> anyhow::Result<()> {
    let start = Instant::now();
    let mut tracker = tracker(start)?;
    tracker.wait(true, start + Duration::from_secs(10));
    tracker.pause(true, start + Duration::from_secs(20));
    tracker.wait(false, start + Duration::from_secs(1000));
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(2000)),
        (false, false)
    );
    tracker.pause(false, start + Duration::from_secs(2010));
    let observation = tracker.snapshot(start + Duration::from_secs(2011));
    assert_eq!(observation.unpaused_idle_ms, 11_000);
    assert_eq!(observation.last_advance_age_ms, None);
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(2600)),
        (true, false)
    );
    Ok(())
}
#[test]
fn heartbeat_and_phase_changes_do_not_extend_real_progress_deadline() -> anyhow::Result<()> {
    let start = Instant::now();
    let mut tracker = tracker(start)?;
    tracker.phase(WorkPhase::Discovering, start + Duration::from_secs(100));
    tracker.phase(WorkPhase::Preparing, start + Duration::from_secs(590));
    let snapshot = tracker.snapshot(start + Duration::from_secs(599));
    snapshot.validate()?;
    assert_eq!(snapshot.last_advance_age_ms, None);
    assert_eq!(snapshot.unpaused_idle_ms, 599_000);
    assert_eq!(snapshot.phase_totals_ms.values().sum::<u64>(), 599_000);
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(599)),
        (false, false)
    );
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(600)),
        (true, false)
    );
    assert!(tracker.snapshot(start + Duration::from_secs(600)).stalled);
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(629)),
        (true, false)
    );
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(630)),
        (true, true)
    );
    tracker.phase(WorkPhase::Finished, start + Duration::from_secs(631));
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(632)),
        (false, false)
    );
    Ok(())
}
#[test]
fn pause_excludes_idle_time_and_only_actual_boundaries_advance_counts() -> anyhow::Result<()> {
    let start = Instant::now();
    let mut tracker = tracker(start)?;
    tracker.capture(start + Duration::from_secs(10));
    tracker.extracted(start + Duration::from_secs(20));
    tracker.pause(true, start + Duration::from_secs(30));
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(3600)),
        (false, false)
    );
    tracker.pause(false, start + Duration::from_secs(3630));
    let snapshot = tracker.snapshot(start + Duration::from_secs(3640));
    snapshot.validate()?;
    assert_eq!(snapshot.unpaused_idle_ms, 20_000);
    assert_eq!(snapshot.last_advance_age_ms, Some(3_620_000));
    assert_eq!(snapshot.total_files, None);
    assert_eq!(
        (
            snapshot.captured_files,
            snapshot.extracted_files,
            snapshot.committed_changes
        ),
        (1, 1, 0)
    );
    tracker.prepared(1, start + Duration::from_secs(3650));
    assert_eq!(
        tracker
            .snapshot(start + Duration::from_secs(3651))
            .committed_changes,
        0
    );
    tracker.committed(1, start + Duration::from_secs(3660));
    let snapshot = tracker.snapshot(start + Duration::from_secs(3661));
    snapshot.validate()?;
    assert_eq!(
        (
            snapshot.prepared_changes,
            snapshot.committed_changes,
            snapshot.publications
        ),
        (1, 1, 1)
    );
    assert_eq!(snapshot.last_advance_age_ms, Some(1000));
    tracker.phase(WorkPhase::Finished, start + Duration::from_secs(3662));
    let terminal = tracker.snapshot(start + Duration::from_secs(3662));
    tracker.pause(true, start + Duration::from_secs(4000));
    let later = tracker.snapshot(start + Duration::from_secs(8000));
    later.validate()?;
    assert_eq!(terminal.elapsed_ms, later.elapsed_ms);
    assert_eq!(terminal.last_advance_age_ms, later.last_advance_age_ms);
    assert!(
        !later.paused,
        "a late control pulse changed a terminal work observation"
    );
    Ok(())
}

#[test]
fn file_reading_keeps_its_phases_and_publication_count() -> anyhow::Result<()> {
    let now = Instant::now();
    let mut tracker = tracker(now)?;
    tracker.indexed(
        &IndexProgress {
            phase: "scan_started",
            ..Default::default()
        },
        now,
    );
    assert_eq!(tracker.snapshot(now).phase, WorkPhase::Discovering);

    tracker.capture(now);
    tracker.extracted(now);
    tracker.phase(WorkPhase::Preparing, now);
    tracker.prepared(1, now);
    assert_eq!(tracker.snapshot(now).phase, WorkPhase::Preparing);

    tracker.phase(WorkPhase::Publishing, now);
    tracker.committed(1, now);
    let published = tracker.snapshot(now);
    assert_eq!(published.phase, WorkPhase::Publishing);
    assert_eq!(published.publications, 1);

    tracker.indexed(
        &IndexProgress {
            phase: "base_coverage_complete",
            committed_artifacts: 1,
            total_artifacts: Some(1),
            ..Default::default()
        },
        now,
    );
    let coverage = tracker.snapshot(now);
    assert_eq!(coverage.phase, WorkPhase::Preparing);
    assert_eq!(coverage.captured_files, 1);
    assert_eq!(coverage.extracted_files, 1);
    assert_eq!(coverage.prepared_changes, 1);
    assert_eq!(coverage.committed_changes, 1);
    assert_eq!(coverage.publications, 1);
    assert_eq!(coverage.indexed_files, Some(1));
    assert_eq!(coverage.total_files, Some(1));
    Ok(())
}

#[test]
fn slow_moving_exclusion_removal_over_ten_minutes_never_stalls_while_stuck_job_does()
-> anyhow::Result<()> {
    let start = Instant::now();
    let mut moving = tracker(start)?;
    moving.activity(Some(WorkActivity::ApplyingExclusion));
    moving.phase(WorkPhase::Preparing, start);
    moving.total_files(Some(1_000));

    // 15 minutes (900 s > 600 s watchdog) of slow but real pre-commit removal progress:
    // prepared_changes advances every 60 s, committed_changes stays 0 until commit.
    for minute in 1..=15 {
        let now = start + Duration::from_secs(minute * 60);
        moving.prepared(50, now);
        assert_eq!(moving.watchdog(now), (false, false));
        let snap = moving.snapshot(now);
        snap.validate()?;
        assert!(!snap.stalled);
        assert_eq!(snap.activity, Some(WorkActivity::ApplyingExclusion));
        assert_eq!(snap.phase, WorkPhase::Preparing);
        assert_eq!(snap.prepared_changes, minute * 50);
        assert_eq!(snap.committed_changes, 0);
        assert_eq!(snap.total_files, Some(1_000));
        assert_eq!(snap.elapsed_ms, minute * 60_000);
    }
    let commit_at = start + Duration::from_secs(905);
    moving.prepared(250, commit_at);
    moving.phase(WorkPhase::Publishing, commit_at);
    moving.committed(1_000, commit_at);
    let committed = moving.snapshot(commit_at);
    committed.validate()?;
    assert_eq!(committed.committed_changes, 1_000);
    assert_eq!(committed.prepared_changes, 1_000);

    // A truly stuck exclusion job still hits the unchanged 600 s stall / 630 s quarantine limits.
    let mut stuck = tracker(start)?;
    stuck.activity(Some(WorkActivity::ApplyingExclusion));
    stuck.phase(WorkPhase::Preparing, start);
    stuck.total_files(Some(1_000));
    stuck.prepared(100, start + Duration::from_secs(10));
    assert_eq!(
        stuck.watchdog(start + Duration::from_secs(609)),
        (false, false)
    );
    assert_eq!(
        stuck.watchdog(start + Duration::from_secs(610)),
        (true, false)
    );
    assert!(stuck.snapshot(start + Duration::from_secs(610)).stalled);
    assert_eq!(
        stuck.watchdog(start + Duration::from_secs(640)),
        (true, true)
    );
    Ok(())
}

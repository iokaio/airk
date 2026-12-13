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
fn long_semantic_preparation_advances_without_claiming_committed_coverage() -> anyhow::Result<()> {
    let start = Instant::now();
    let mut tracker = tracker(start)?;
    for seconds in [120, 400, 700, 1000] {
        let now = start + Duration::from_secs(seconds);
        tracker.semantic_prepared(now);
        assert_eq!(tracker.watchdog(now), (false, false));
    }
    let snapshot = tracker.snapshot(start + Duration::from_secs(1001));
    assert_eq!(snapshot.last_advance_age_ms, Some(1000));
    assert_eq!(snapshot.publications, 0);
    assert_eq!(snapshot.committed_changes, 0);
    assert_eq!(snapshot.completed_semantic_units, None);
    assert_eq!(
        tracker.watchdog(start + Duration::from_secs(1600)),
        (true, false)
    );
    Ok(())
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
fn vector_build_reports_embedding_and_counts_committed_batches() -> anyhow::Result<()> {
    let start = Instant::now();
    let mut tracker = tracker(start)?;
    let embedding_started = IndexProgress {
        phase: "enrichment_started",
        ..Default::default()
    };
    tracker.indexed(&embedding_started, start);
    let initial = tracker.snapshot(start);
    assert_eq!(initial.phase, WorkPhase::Embedding);
    assert_eq!(initial.publications, 0);
    assert_eq!(tracker.vector_counts(), None);

    let first_commit = start + Duration::from_secs(1);
    tracker.indexed(
        &IndexProgress {
            phase: "enrichment_committed",
            selected_artifacts: Some(7),
            completed_artifacts: Some(3),
            completed_units: Some(21),
            ..Default::default()
        },
        first_commit,
    );
    let first = tracker.snapshot(first_commit);
    assert_eq!(first.phase, WorkPhase::Publishing);
    assert_eq!(first.publications, 1);
    assert_eq!(first.completed_semantic_units, Some(21));
    let counts = tracker.vector_counts().expect("first batch counts");
    assert_eq!(
        (counts.vector_selected_files, counts.vector_completed_files),
        (7, 3)
    );

    let next_batch = start + Duration::from_secs(2);
    tracker.indexed(&embedding_started, next_batch);
    tracker.semantic_prepared(next_batch);
    let between = tracker.snapshot(next_batch);
    assert_eq!(between.phase, WorkPhase::Embedding);
    assert_eq!(between.publications, 1);
    assert_eq!(tracker.vector_counts(), Some(counts));

    let second_commit = start + Duration::from_secs(3);
    tracker.indexed(
        &IndexProgress {
            phase: "enrichment_committed",
            selected_artifacts: Some(7),
            completed_artifacts: Some(7),
            completed_units: Some(45),
            ..Default::default()
        },
        second_commit,
    );
    let second = tracker.snapshot(second_commit);
    assert_eq!(second.phase, WorkPhase::Publishing);
    assert_eq!(second.publications, 2);
    assert_eq!(second.completed_semantic_units, Some(45));
    assert_eq!(second.committed_changes, 0);
    let counts = tracker.vector_counts().expect("second batch counts");
    assert_eq!(
        (counts.vector_selected_files, counts.vector_completed_files),
        (7, 7)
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
            selected_artifacts: Some(1),
            completed_artifacts: Some(0),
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
    assert_eq!(tracker.vector_counts(), None);

    // A rebuild can embed inline after reading sources.
    tracker.phase(WorkPhase::Preparing, now);
    tracker.semantic_prepared(now);
    assert_eq!(tracker.snapshot(now).phase, WorkPhase::Preparing);
    tracker.phase(WorkPhase::Publishing, now);
    tracker.indexed(
        &IndexProgress {
            phase: "enrichment_committed",
            selected_artifacts: Some(1),
            completed_artifacts: Some(1),
            completed_units: Some(3),
            ..Default::default()
        },
        now,
    );
    let inline = tracker.snapshot(now);
    assert_eq!(inline.phase, WorkPhase::Publishing);
    assert_eq!(inline.publications, 1);
    assert_eq!(inline.committed_changes, 1);
    assert_eq!(inline.completed_semantic_units, Some(3));
    Ok(())
}

#[test]
fn vector_commit_drops_incoherent_file_counts() -> anyhow::Result<()> {
    let start = Instant::now();
    let mut tracker = tracker(start)?;
    tracker.indexed(
        &IndexProgress {
            phase: "enrichment_committed",
            selected_artifacts: Some(3),
            completed_artifacts: Some(7),
            ..Default::default()
        },
        start + Duration::from_secs(1),
    );
    assert_eq!(tracker.vector_file_counts, None);
    Ok(())
}

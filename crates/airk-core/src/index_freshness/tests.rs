// SPDX-License-Identifier: Apache-2.0
//! Expected answers come from the freshness contract, written out by hand.
use super::*;
use crate::{identity::Incarnation, service_watch::WatchMark};
use FreshnessReason as Reason;
use IndexFreshness as State;

const STARTED: u64 = 10_000;
const COMPLETED: u64 = 12_000;
const NOW: u64 = 60_000;

fn token(generation: u64) -> RevisionToken {
    RevisionToken {
        incarnation: Incarnation::from_bytes([7; 16]),
        generation,
        revision: Sha256Digest::from_bytes([generation as u8; 32]),
    }
}
fn job(byte: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([byte; 32])
}
/// What the watcher had reported when the proof's scan began: its 20th change
/// notice, during unbroken watch number 4.
fn mark() -> WatchMark {
    WatchMark {
        watcher: Incarnation::from_bytes([8; 16]),
        configuration_epoch: 3,
        gap_epoch: Some(4),
        changes: 20,
    }
}
fn opened(proof: &mut Reconciliation) -> &mut WatchMark {
    proof.watch.as_mut().unwrap().mark.as_mut().unwrap()
}
fn proof(generation: u64) -> Reconciliation {
    Reconciliation {
        version: 1,
        publication: token(generation),
        sources: job(90),
        roots: Some(job(92)),
        watch: Some(WatchOpening {
            mode: WatchEvidence::Native,
            configuration_epoch: 3,
            mark: Some(mark()),
        }),
        refresh: Some(RefreshAttempt {
            job_id: job(1),
            attempt: 1,
        }),
        started_unix_ms: STARTED,
        completed_unix_ms: COMPLETED,
        in_use_files: 0,
    }
}
fn succeeded(id: u8, generation: u64) -> SourceAttempt {
    SourceAttempt {
        job: Some(job(id)),
        attempt: Some(1),
        outcome: AttemptOutcome::Succeeded,
        publication: Some(token(generation)),
        failure: None,
    }
}
/// The watcher's report after job 1 ended, with nothing new since the scan.
fn reading() -> WatchReading {
    WatchReading {
        report: 70,
        mark: mark(),
        pending: false,
        roots: Some(job(92)),
        closed: Some(job(1)),
    }
}
fn watched() -> SourceObservation {
    SourceObservation {
        observed_unix_ms: NOW - 500,
        watch: WatchEvidence::Native,
        configuration_epoch: 3,
        reading: Some(reading()),
        pending: false,
        paused: false,
        active: None,
        attempt: Some(succeeded(1, 5)),
    }
}
/// The same folder after a notice that the scan had not been told about.
fn changed() -> SourceObservation {
    let mut source = watched();
    source.reading.as_mut().unwrap().mark.changes = 21;
    source
}
fn unwatched() -> SourceObservation {
    SourceObservation {
        watch: WatchEvidence::Off,
        reading: None,
        ..watched()
    }
}
fn input(source: SourceObservation) -> FreshnessInput {
    FreshnessInput {
        index_id: None,
        now_unix_ms: NOW,
        publication: Some(token(5)),
        superseded: false,
        sources: Some(job(90)),
        reconciliation: Some(proof(5)),
        source: Some(source),
        live: true,
        receipt: None,
        changes: None,
        whole_folder: true,
    }
}
/// A reader that waited for the refresh, which began as the folder is watched
/// in `source`.
fn waiting(source: SourceObservation) -> FreshnessInput {
    let mut proof = proof(5);
    if source.watch != WatchEvidence::Native {
        proof.watch = Some(WatchOpening {
            mode: source.watch,
            configuration_epoch: 3,
            mark: None,
        });
    }
    FreshnessInput {
        reconciliation: Some(proof.clone()),
        receipt: Some(RefreshReceipt { proof }),
        ..input(source)
    }
}
#[track_caller]
fn expect(input: &FreshnessInput, state: State, reason: Option<Reason>) -> FolderFreshness {
    let report = derive(input);
    assert_eq!((report.state, report.reason), (state, reason), "{report:?}");
    report
}

#[test]
fn an_unbroken_watch_since_a_full_reconciliation_is_current_as_of_that_reconciliation() {
    let report = expect(&input(watched()), State::Current, None);
    assert_eq!(report.checked_unix_ms, 12_000);
    assert_eq!(report.last_reconciled_unix_ms, Some(12_000));
}

/// Every way to lose a notice leaves another watcher, epoch or directory. The
/// clock readings are the same throughout, so they cannot decide anything.
#[test]
fn a_healthy_watch_that_is_not_the_one_the_scan_began_under_is_a_gap() {
    type Edit = fn(&mut SourceObservation);
    let cases: [(&str, Edit); 7] = [
        ("restarted watcher, same numbers", |source| {
            source.reading.as_mut().unwrap().mark.watcher = Incarnation::from_bytes([9; 16]);
        }),
        ("reinstalled configuration", |source| {
            source.reading.as_mut().unwrap().mark.configuration_epoch = 4;
        }),
        ("overflow, then a healthy watch", |source| {
            source.reading.as_mut().unwrap().mark.gap_epoch = Some(5);
        }),
        ("overflow, not yet healthy", |source| {
            source.reading.as_mut().unwrap().mark.gap_epoch = None;
        }),
        ("another directory at the root's path", |source| {
            source.reading.as_mut().unwrap().roots = Some(job(93));
        }),
        ("a root that cannot be identified", |source| {
            source.reading.as_mut().unwrap().roots = None;
        }),
        ("no watcher", |source| source.reading = None),
    ];
    for (case, edit) in cases {
        let mut source = watched();
        edit(&mut source);
        let report = derive(&input(source));
        assert_eq!(
            (report.state, report.reason),
            (State::Unknown, Some(Reason::WatchGap)),
            "{case}"
        );
        assert_eq!(report.last_reconciled_unix_ms, Some(12_000), "{case}");
        assert_eq!(report.checked_unix_ms, 60_000, "{case}");
    }
}

#[test]
fn a_scan_that_began_without_an_unbroken_watch_or_known_roots_is_never_extended() {
    type Edit = fn(&mut Reconciliation);
    let cases: [Edit; 5] = [
        |proof| proof.watch = None,
        |proof| proof.watch.as_mut().unwrap().mark = None,
        |proof| opened(proof).gap_epoch = None,
        |proof| proof.roots = None,
        // The root was replaced between the scan and the watcher's report.
        |proof| proof.roots = Some(job(94)),
    ];
    for edit in cases {
        let mut unproven = input(watched());
        edit(unproven.reconciliation.as_mut().unwrap());
        expect(&unproven, State::Unknown, Some(Reason::WatchGap));
    }
    // Two unknowns are not the same root.
    let mut source = watched();
    source.reading.as_mut().unwrap().roots = None;
    let mut unproven = input(source);
    unproven.reconciliation.as_mut().unwrap().roots = None;
    expect(&unproven, State::Unknown, Some(Reason::WatchGap));
}

#[test]
fn a_clock_set_back_during_or_after_the_scan_decides_nothing() {
    let mut early = input(watched());
    early.now_unix_ms = STARTED - 5_000;
    early.source.as_mut().unwrap().observed_unix_ms = STARTED - 5_000;
    let report = expect(&early, State::Current, None);
    assert_eq!(report.checked_unix_ms, 12_000);
    let mut late = input(changed());
    late.now_unix_ms = STARTED - 5_000;
    expect(&late, State::ChangesDetected, None);
    // Equal times on either side of a restart.
    let mut restarted = input(watched());
    restarted.now_unix_ms = COMPLETED;
    let source = restarted.source.as_mut().unwrap();
    source.observed_unix_ms = COMPLETED;
    source.reading.as_mut().unwrap().mark.watcher = Incarnation::from_bytes([9; 16]);
    expect(&restarted, State::Unknown, Some(Reason::WatchGap));
}

#[test]
fn a_notice_after_the_scans_opening_report_is_outstanding_even_when_the_scan_succeeded() {
    let report = expect(&input(changed()), State::ChangesDetected, None);
    assert_eq!(report.changes, None, "a notice is not a file count");
    // The change stays known when the watcher that saw it stops.
    let mut source = changed();
    source.reading.as_mut().unwrap().mark.gap_epoch = None;
    expect(
        &input(source),
        State::ChangesDetected,
        Some(Reason::WatchGap),
    );
    // Another watcher's count cannot be compared with this one's.
    let mut source = changed();
    source.reading.as_mut().unwrap().mark.watcher = Incarnation::from_bytes([9; 16]);
    expect(&input(source), State::Unknown, Some(Reason::WatchGap));
}

#[test]
fn a_measured_count_is_shown_only_for_detected_changes_to_an_authorized_caller() {
    let mut measured = input(changed());
    measured.changes = Some(3);
    assert_eq!(derive(&measured).changes, Some(3));
    measured.whole_folder = false;
    assert_eq!(derive(&measured).changes, None);
    let mut current = input(watched());
    current.changes = Some(3);
    assert_eq!(derive(&current).changes, None);
}

#[test]
fn notices_still_on_their_way_hold_back_a_current_answer() {
    let mut source = watched();
    source.pending = true;
    expect(
        &input(source.clone()),
        State::Unknown,
        Some(Reason::ReconciliationPending),
    );
    source.paused = true;
    expect(&input(source), State::Unknown, Some(Reason::Paused));
    // The watcher has not yet emptied its queue since the job ended, or last
    // did so for an earlier job.
    for closed in [None, Some(job(9))] {
        let mut source = watched();
        source.reading.as_mut().unwrap().closed = closed;
        expect(
            &input(source),
            State::Unknown,
            Some(Reason::ReconciliationPending),
        );
    }
    // A pause with nothing outstanding leaves the evidence as it was.
    let mut source = watched();
    source.paused = true;
    expect(&input(source), State::Current, None);
}

#[test]
fn only_a_running_job_is_refreshing() {
    let mut source = unwatched();
    source.active = Some(RefreshJob::simple(job(2), 4, Some(9)));
    let mut running = input(source.clone());
    let report = expect(&running, State::Refreshing, None);
    assert_eq!(report.job, source.active);
    assert_eq!(report.last_reconciled_unix_ms, Some(12_000));
    // Waiting for another job's receipt does not turn this into an answer.
    running.receipt = Some(RefreshReceipt { proof: proof(5) });
    expect(&running, State::Refreshing, None);
    // A first scan shows progress without vouching for a partial publication.
    let mut first = input(source.clone());
    first.reconciliation = None;
    expect(&first, State::Refreshing, Some(Reason::NeverIndexed));
    // Queued, paused or blocked work is job status, not a refresh.
    source.active = None;
    source.pending = true;
    for paused in [false, true] {
        source.paused = paused;
        assert_eq!(derive(&input(source.clone())).state, State::Unknown);
    }
    // A paused sample cannot claim a running job either.
    source.active = Some(RefreshJob::simple(job(2), 4, Some(9)));
    let report = expect(&input(source), State::Unknown, Some(Reason::Paused));
    assert_eq!(report.job, None);
}

#[test]
fn a_later_failed_or_canceled_attempt_defeats_current_and_keeps_the_earlier_date() {
    for (outcome, code, reason) in [
        (
            AttemptOutcome::Failed,
            Some(FailureCode::SourceUnavailable),
            Reason::ReconciliationFailed,
        ),
        (
            AttemptOutcome::Canceled,
            None,
            Reason::ReconciliationInterrupted,
        ),
    ] {
        let mut source = watched();
        source.attempt = Some(SourceAttempt {
            job: Some(job(3)),
            attempt: Some(1),
            outcome,
            publication: None,
            failure: code,
        });
        let report = expect(&input(source.clone()), State::Unknown, Some(reason));
        assert_eq!(report.last_reconciled_unix_ms, Some(12_000));
        assert_eq!(report.failure, code);
        // A known change stays visible beside the failure.
        source.reading = changed().reading;
        expect(&input(source), State::ChangesDetected, Some(reason));
    }
}

#[test]
fn a_waited_refresh_is_a_dated_check_without_watching_and_says_what_it_lacks() {
    expect(&input(unwatched()), State::Unknown, Some(Reason::Unwatched));
    let report = expect(
        &waiting(unwatched()),
        State::Current,
        Some(Reason::Unwatched),
    );
    assert_eq!(report.checked_unix_ms, 12_000);
    let mut polled = unwatched();
    polled.watch = WatchEvidence::Polled;
    expect(&input(polled.clone()), State::Unknown, Some(Reason::Polled));
    expect(&waiting(polled), State::Current, Some(Reason::Polled));

    // Only the exact proof counts: another attempt of the same job, another
    // job, or the same job over another publication proves nothing here.
    type Edit = fn(&mut Reconciliation);
    let others: [Edit; 4] = [
        |proof| proof.refresh.as_mut().unwrap().attempt = 2,
        |proof| proof.refresh.as_mut().unwrap().job_id = job(2),
        |proof| proof.refresh = None,
        |proof| proof.publication = token(4),
    ];
    for edit in others {
        let mut other = waiting(unwatched());
        edit(&mut other.receipt.as_mut().unwrap().proof);
        expect(&other, State::Unknown, Some(Reason::Unwatched));
    }
}

#[test]
fn a_waited_refresh_does_not_hide_anything_outstanding() {
    // Later work is known only as pending; nothing dates it.
    let mut pending = unwatched();
    pending.pending = true;
    expect(
        &waiting(pending),
        State::Unknown,
        Some(Reason::ReconciliationPending),
    );
    // A later success names another publication or another job.
    for attempt in [succeeded(1, 4), succeeded(4, 5)] {
        let mut later = unwatched();
        later.attempt = Some(attempt);
        expect(
            &waiting(later),
            State::Unknown,
            Some(Reason::ReconciliationPending),
        );
    }
    let mut unfinished = unwatched();
    unfinished.attempt = None;
    expect(
        &waiting(unfinished),
        State::Unknown,
        Some(Reason::ReconciliationPending),
    );
    let mut canceled = unwatched();
    canceled.attempt = Some(SourceAttempt {
        job: Some(job(4)),
        attempt: Some(1),
        outcome: AttemptOutcome::Canceled,
        publication: None,
        failure: None,
    });
    expect(
        &waiting(canceled),
        State::Unknown,
        Some(Reason::ReconciliationInterrupted),
    );
    expect(&waiting(changed()), State::ChangesDetected, None);
    // With native watching on, a gap since the check defeats the check too.
    let mut gap = watched();
    gap.reading.as_mut().unwrap().mark.gap_epoch = Some(5);
    expect(&waiting(gap), State::Unknown, Some(Reason::WatchGap));
}

/// Nothing here is pending. Only the way the folder was and is watched differs.
#[test]
fn a_waited_refresh_does_not_survive_the_end_of_native_watching() {
    // The watcher was lost and nothing has replaced it.
    let mut released = watched();
    let reading = released.reading.as_mut().unwrap();
    reading.mark.gap_epoch = None;
    reading.roots = None;
    reading.closed = None;
    expect(&waiting(released), State::Unknown, Some(Reason::WatchGap));
    // The folder became too large, or its watching was turned off. The check was
    // of a natively watched folder, with or without a watcher's report.
    for (mode, reason) in [
        (WatchEvidence::Polled, Reason::Polled),
        (WatchEvidence::Off, Reason::Unwatched),
    ] {
        for mark in [Some(mark()), None] {
            let mut after = waiting(SourceObservation {
                watch: mode,
                ..unwatched()
            });
            let opening = Some(WatchOpening {
                mode: WatchEvidence::Native,
                configuration_epoch: 3,
                mark,
            });
            after.reconciliation.as_mut().unwrap().watch = opening;
            after.receipt.as_mut().unwrap().proof.watch = opening;
            expect(&after, State::Unknown, Some(reason));
        }
        // Watching went on and off again after the check, or the service could
        // not say how the folder was watched.
        let mut toggled = waiting(SourceObservation {
            watch: mode,
            configuration_epoch: 5,
            ..unwatched()
        });
        expect(&toggled, State::Unknown, Some(reason));
        toggled.reconciliation.as_mut().unwrap().watch = None;
        toggled.receipt.as_mut().unwrap().proof.watch = None;
        expect(&toggled, State::Unknown, Some(reason));
    }
}

#[test]
fn a_waited_refresh_needs_every_root_identified() {
    let mut unproven = waiting(unwatched());
    unproven.reconciliation.as_mut().unwrap().roots = None;
    unproven.receipt.as_mut().unwrap().proof.roots = None;
    expect(&unproven, State::Unknown, Some(Reason::Unwatched));
}

/// Job 1 succeeded at its second attempt; the stored check is of its first.
#[test]
fn another_attempt_of_the_same_job_does_not_settle_a_check() {
    let mut second = succeeded(1, 5);
    second.attempt = Some(2);
    for source in [watched(), unwatched()] {
        expect(
            &waiting(SourceObservation {
                attempt: Some(second.clone()),
                ..source.clone()
            }),
            State::Unknown,
            Some(Reason::ReconciliationPending),
        );
        // The service has dropped the job's record and kept its outcome.
        let mut rotated = succeeded(1, 5);
        rotated.attempt = None;
        let report = derive(&waiting(SourceObservation {
            attempt: Some(rotated),
            ..source
        }));
        assert_eq!(report.state, State::Current);
    }
}

/// One sample said `current`. Each case is what the watcher's board says when
/// the answer is delivered.
#[test]
fn a_sample_supports_only_what_the_watcher_still_reports() {
    let delivered = |now: Option<WatchReading>| {
        let source = watched().confirmed_by(now.as_ref());
        let report = derive(&input(source));
        (report.state, report.reason)
    };
    assert_eq!(delivered(Some(reading())), (State::Current, None));
    let gap = (State::Unknown, Some(Reason::WatchGap));
    let outstanding = (State::Unknown, Some(Reason::ReconciliationPending));
    let next = WatchReading {
        report: 71,
        ..reading()
    };
    let marked = |mark| Some(WatchReading { mark, ..next });
    // No watcher speaks for the folder any longer.
    assert_eq!(delivered(None), gap);
    // The watcher was released, or its native backend lost notices.
    let broken = WatchMark {
        gap_epoch: None,
        ..mark()
    };
    assert_eq!(delivered(marked(broken)), gap);
    // It has already recovered, with another unbroken watch.
    let recovered = WatchMark {
        gap_epoch: Some(5),
        ..mark()
    };
    assert_eq!(delivered(marked(recovered)), gap);
    // The folder has another configuration, or another watcher.
    let rebound = WatchMark {
        configuration_epoch: 4,
        ..mark()
    };
    assert_eq!(delivered(marked(rebound)), gap);
    let replaced = WatchMark {
        watcher: Incarnation::from_bytes([9; 16]),
        changes: 900,
        ..mark()
    };
    assert_eq!(delivered(marked(replaced)), gap);
    // A file changed.
    let changed = WatchMark {
        changes: 21,
        ..mark()
    };
    assert_eq!(delivered(marked(changed)), (State::ChangesDetected, None));
    // Something was reported and settled again before this reader looked.
    assert_eq!(delivered(Some(next)), outstanding);
    // Notices wait in the watcher's queue, so its closing report is withheld.
    assert_eq!(
        delivered(Some(WatchReading {
            closed: None,
            ..reading()
        })),
        outstanding
    );
}

#[test]
fn a_reconciliation_proves_only_its_own_publication_and_sources() {
    let mut later = input(watched());
    later.publication = Some(token(6));
    expect(
        &later,
        State::Unknown,
        Some(Reason::ReconciliationInterrupted),
    );
    let mut rebound = input(watched());
    rebound.sources = Some(job(91));
    expect(
        &rebound,
        State::Unknown,
        Some(Reason::ReconciliationPending),
    );
    let mut empty = input(watched());
    empty.reconciliation = None;
    let report = expect(&empty, State::Unknown, Some(Reason::NeverIndexed));
    assert_eq!(report.last_reconciled_unix_ms, None);
    empty = input(watched());
    empty.publication = None;
    expect(&empty, State::Unknown, Some(Reason::NeverIndexed));
    let mut silent = input(watched());
    silent.source = None;
    expect(&silent, State::Unknown, Some(Reason::EvidenceUnavailable));
}

/// The sample and the record can still agree on a publication that is no longer
/// the selected one. Only a running scan says more than that.
#[test]
fn a_superseded_publication_is_never_current() {
    let superseded = |source| FreshnessInput {
        superseded: true,
        ..input(source)
    };
    let interrupted = Some(Reason::ReconciliationInterrupted);
    expect(&input(watched()), State::Current, None);
    expect(&superseded(watched()), State::Unknown, interrupted);
    let mut changed = watched();
    changed.reading.as_mut().expect("a reading").mark.changes += 1;
    expect(&input(changed.clone()), State::ChangesDetected, None);
    expect(&superseded(changed), State::Unknown, interrupted);
    let mut running = watched();
    running.active = Some(RefreshJob::simple(job(2), 0, None));
    expect(&superseded(running), State::Refreshing, None);
}

#[test]
fn an_old_sample_reports_facts_and_supports_nothing() {
    let old = |source| FreshnessInput {
        live: false,
        receipt: Some(RefreshReceipt { proof: proof(5) }),
        ..input(source)
    };
    for source in [watched(), unwatched()] {
        expect(
            &old(source),
            State::Unknown,
            Some(Reason::EvidenceUnavailable),
        );
    }
    let mut running = watched();
    running.active = Some(RefreshJob::simple(job(2), 0, None));
    let report = expect(
        &old(running),
        State::Unknown,
        Some(Reason::EvidenceUnavailable),
    );
    assert_eq!(report.job, None);
    expect(&old(changed()), State::ChangesDetected, None);
}

/// Whatever happens outside the part a caller may read, the whole report it
/// gets is one of two. Only the one bit remains.
#[test]
fn a_caller_without_the_whole_folder_sees_current_or_one_content_free_unknown() {
    let seen = |source: SourceObservation| {
        derive(&FreshnessInput {
            changes: Some(3),
            whole_folder: false,
            ..input(source)
        })
    };
    let unknown = FolderFreshness {
        index_id: None,
        describes: FreshnessCoverage::Selection,
        state: State::Unknown,
        reason: Some(Reason::EvidenceUnavailable),
        checked_unix_ms: 60_000,
        last_reconciled_unix_ms: None,
        changes: None,
        job: None,
        failure: None,
    };
    assert_eq!(
        seen(watched()),
        FolderFreshness {
            state: State::Current,
            reason: None,
            checked_unix_ms: 12_000,
            last_reconciled_unix_ms: Some(12_000),
            ..unknown.clone()
        }
    );
    let mut running = watched();
    running.active = Some(RefreshJob::simple(job(2), 4, Some(9)));
    let mut pending = watched();
    pending.pending = true;
    let mut paused = pending.clone();
    paused.paused = true;
    let mut failed = watched();
    failed.attempt = Some(SourceAttempt {
        job: Some(job(3)),
        attempt: Some(1),
        outcome: AttemptOutcome::Failed,
        publication: None,
        failure: Some(FailureCode::SourceUnavailable),
    });
    let mut gap = watched();
    gap.reading = None;
    for source in [
        running,
        pending,
        paused,
        failed,
        gap,
        changed(),
        unwatched(),
    ] {
        assert_eq!(seen(source.clone()), unknown, "{source:?}");
    }
    let mut never = input(watched());
    never.whole_folder = false;
    never.reconciliation = None;
    assert_eq!(derive(&never), unknown);
    // A waited check with watching off is current without naming its limit.
    let mut waited = waiting(unwatched());
    waited.whole_folder = false;
    let report = derive(&waited);
    assert_eq!((report.state, report.reason), (State::Current, None));
}

#[test]
fn a_failure_code_is_one_of_a_closed_list() -> Result<()> {
    for (code, public) in [
        ("source_unavailable", "source_unavailable"),
        ("source_root_changed", "source_changed"),
        ("source_file_in_use", "source_file_in_use"),
        (
            "ignore_control_git_reference",
            "ignore_control_git_reference",
        ),
        ("ignore_control_git_layout", "ignore_control_git_layout"),
        (
            "ignore_control_git_name_equivalence",
            "ignore_control_git_layout",
        ),
        (
            "ignore_control_git_unreadable",
            "ignore_control_git_unreadable",
        ),
        ("sqlite_storage_full", "storage_full"),
        ("storage_quota_collection", "storage_quota_reached"),
        ("index_old_format", "index_old_format"),
        ("quota_ledger_busy", "index_busy"),
        ("work_stalled", "work_stalled"),
        (
            "interrupted_maintenance_or_retry_exhausted",
            "work_interrupted",
        ),
        // An error number, a path or an unheard-of code never gets out.
        ("sqlite_error_5386", "refresh_failed"),
        ("c_users_someone_notes", "refresh_failed"),
        ("", "refresh_failed"),
    ] {
        assert_eq!(serde_json::to_value(FailureCode::of_job(code))?, public);
    }
    Ok(())
}

#[test]
fn a_mixed_selection_reports_its_worst_folder() {
    let of = |state| FolderFreshness {
        state,
        ..FolderFreshness::unavailable(None, FreshnessCoverage::Folder, NOW)
    };
    let all = [
        State::Current,
        State::Refreshing,
        State::ChangesDetected,
        State::Unknown,
    ]
    .map(of);
    assert_eq!(State::summary(&all), Some(State::Unknown));
    assert_eq!(State::summary(&all[..3]), Some(State::ChangesDetected));
    assert_eq!(State::summary(&all[..2]), Some(State::Refreshing));
    assert_eq!(State::summary(&all[..1]), Some(State::Current));
    assert_eq!(State::summary(&[]), None);
}

#[test]
fn the_wire_names_and_the_stored_record_are_fixed() -> Result<()> {
    let report = derive(&input(watched()));
    assert_eq!(
        serde_json::to_value(&report)?,
        serde_json::json!({"describes":"folder","state":"current","checked_unix_ms":12_000,"last_reconciled_unix_ms":12_000})
    );
    assert_eq!(
        serde_json::to_value(FolderFreshness::unavailable(
            None,
            FreshnessCoverage::Selection,
            9
        ))?,
        serde_json::json!({"describes":"selection","state":"unknown","reason":"evidence_unavailable","checked_unix_ms":9})
    );
    let record = proof(5);
    let bytes = record.encode()?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes)?,
        serde_json::json!({"version":1,
            "publication":format!("airk-r1:{}:5:{}", "07".repeat(16), "05".repeat(32)),
            "sources":"5a".repeat(32),"roots":"5c".repeat(32),
            "watch":{"mode":"native","configuration_epoch":3,
                "mark":{"watcher":"08".repeat(16),"configuration_epoch":3,"gap_epoch":4,"changes":20}},
            "refresh":{"job_id":"01".repeat(32),"attempt":1},
            "started_unix_ms":10_000,"completed_unix_ms":12_000})
    );
    assert_eq!(Reconciliation::decode(&bytes)?, record);
    assert_eq!(
        serde_json::to_value(RefreshReceipt {
            proof: record.clone()
        })?,
        serde_json::json!({"proof":serde_json::from_slice::<serde_json::Value>(&bytes)?})
    );
    // The largest record stays inside its bound.
    let mut largest = proof(u64::MAX);
    largest.started_unix_ms = u64::MAX;
    largest.completed_unix_ms = u64::MAX;
    largest.refresh.as_mut().unwrap().attempt = u32::MAX;
    largest.watch.as_mut().unwrap().configuration_epoch = u64::MAX;
    let mark = opened(&mut largest);
    mark.configuration_epoch = u64::MAX;
    mark.gap_epoch = Some(u64::MAX);
    mark.changes = u64::MAX;
    assert!(largest.encode()?.len() <= MAX_RECONCILIATION_BYTES);
    let mut spaced = bytes.clone();
    spaced.push(b' ');
    assert!(Reconciliation::decode(&spaced).is_err());
    let mut reversed = record.clone();
    reversed.completed_unix_ms = STARTED - 1;
    assert!(reversed.encode().is_err());
    let mut other = record;
    other.version = 2;
    assert!(other.encode().is_err());
    Ok(())
}

#[test]
fn an_observation_with_a_code_for_a_success_or_impossible_progress_is_refused() {
    assert!(watched().validate().is_ok());
    let mut source = watched();
    source.attempt.as_mut().unwrap().failure = Some(FailureCode::SourceUnavailable);
    assert!(source.validate().is_err());
    let mut source = watched();
    source.active = Some(RefreshJob::simple(job(2), 3, Some(2)));
    assert!(source.validate().is_err());
}

/// The bytes are written by hand: path length and path, volume, file number,
/// then the creation time with its marker, or the marker alone. A script that
/// shares no code with AIRK framed and hashed them.
#[test]
fn the_scanned_roots_are_digested_once_in_any_order() {
    let first = b"\0\0\0\0\0\0\0\x07/work/a\
        \0\0\0\0\0\0\0\x01\
        \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x02\
        \x01\0\0\0\0\0\0\0\x03"
        .to_vec();
    let second = b"\0\0\0\0\0\0\0\x07/work/b\
        \0\0\0\0\0\0\0\x01\
        \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x02\
        \0"
    .to_vec();
    assert_eq!(
        scanned_roots_digest(vec![second.clone(), first.clone(), second]).to_string(),
        "af7fdb370d8221a19043dfe2029ef13a4f5056327c915bc5189e20771edf64aa"
    );
    assert_eq!(
        scanned_roots_digest(vec![first]).to_string(),
        "408cbf443313a1b3f7271250a28b1dfc531439f5bdf9f78ed770f5fcc42df506"
    );
}

/// B7: a narrowed read keeps only `current` and its date; every count, job,
/// failure and reason of the whole folder is dropped.
#[test]
fn a_narrowed_read_keeps_only_current_and_its_date() {
    let index_id = Some(crate::index_catalog::IndexId::from_identity(
        Incarnation::from_bytes([9; 16]),
    ));
    let folder = |state, reason| FolderFreshness {
        index_id,
        describes: FreshnessCoverage::Folder,
        state,
        reason,
        checked_unix_ms: COMPLETED,
        last_reconciled_unix_ms: Some(COMPLETED),
        changes: Some(3),
        job: Some(RefreshJob::simple(job(1), 1, Some(2))),
        failure: Some(FailureCode::RefreshFailed),
    };
    assert_eq!(
        folder(State::Current, Some(Reason::Polled)).narrowed(NOW),
        FolderFreshness {
            index_id,
            describes: FreshnessCoverage::Selection,
            state: State::Current,
            reason: None,
            checked_unix_ms: COMPLETED,
            last_reconciled_unix_ms: Some(COMPLETED),
            changes: None,
            job: None,
            failure: None,
        }
    );
    for state in [State::ChangesDetected, State::Refreshing, State::Unknown] {
        assert_eq!(
            folder(state, Some(Reason::WatchGap)).narrowed(NOW),
            FolderFreshness {
                index_id,
                describes: FreshnessCoverage::Selection,
                state: State::Unknown,
                reason: Some(Reason::EvidenceUnavailable),
                checked_unix_ms: NOW,
                last_reconciled_unix_ms: None,
                changes: None,
                job: None,
                failure: None,
            }
        );
    }
}

#[test]
fn no_answer_is_longer_than_the_reserved_one() -> Result<()> {
    // Every branch of the derivation, with dates, progress and a failure as
    // long as they are written before the year 2286.
    const LATE: u64 = 9_999_999_999_999;
    let bytes =
        |report: &FolderFreshness| -> Result<usize> { Ok(serde_json::to_vec(report)?.len()) };
    let failures = [
        None,
        Some(FailureCode::SourceUnavailable),
        Some(FailureCode::SourceChanged),
        Some(FailureCode::SourceLimitExceeded),
        Some(FailureCode::SourceFileInUse),
        Some(FailureCode::IgnoreControlGitReference),
        Some(FailureCode::IgnoreControlGitLayout),
        Some(FailureCode::IgnoreControlGitUnreadable),
        Some(FailureCode::ProtectedSourceBoundary),
        Some(FailureCode::StorageFull),
        Some(FailureCode::StorageQuotaReached),
        Some(FailureCode::IndexOldFormat),
        Some(FailureCode::IndexDamaged),
        Some(FailureCode::IndexBusy),
        Some(FailureCode::WorkStalled),
        Some(FailureCode::WorkInterrupted),
        Some(FailureCode::RefreshFailed),
    ];
    let running = RefreshJob::simple(job(2), u64::from(u32::MAX), Some(u64::from(u32::MAX)));
    let mut seen = std::collections::BTreeSet::new();
    for source in [watched(), changed(), unwatched()] {
        for (active, pending, paused) in [
            (Some(running), false, false),
            (None, false, false),
            (None, true, false),
            (None, true, true),
        ] {
            for outcome in [AttemptOutcome::Failed, AttemptOutcome::Canceled] {
                for failure in failures {
                    let failure = failure.filter(|_| outcome == AttemptOutcome::Failed);
                    for (scanned, whole_folder) in
                        [(true, true), (false, true), (true, false), (false, false)]
                    {
                        let mut source = source.clone();
                        (source.active, source.pending, source.paused) = (active, pending, paused);
                        if failure.is_some() || outcome == AttemptOutcome::Canceled {
                            source.attempt = Some(SourceAttempt {
                                outcome,
                                failure,
                                ..succeeded(3, 5)
                            });
                        }
                        let mut input = input(source);
                        input.now_unix_ms = LATE;
                        input.changes = Some(u64::from(u32::MAX));
                        input.whole_folder = whole_folder;
                        input.reconciliation = scanned.then(|| Reconciliation {
                            completed_unix_ms: LATE,
                            ..proof(5)
                        });
                        let report = derive(&input);
                        seen.insert((report.state, report.describes == FreshnessCoverage::Folder));
                        let longest = report.longest();
                        assert_eq!(longest.describes, report.describes);
                        assert!(
                            bytes(&report)? <= bytes(&longest)?,
                            "{report:?} is longer than {longest:?}"
                        );
                    }
                }
            }
        }
    }
    // The states a whole folder has, and the two that a part of one shows.
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        [
            (State::Unknown, false),
            (State::Unknown, true),
            (State::ChangesDetected, true),
            (State::Refreshing, true),
            (State::Current, false),
            (State::Current, true),
        ]
    );
    Ok(())
}

#[test]
fn non_reconcile_job_does_not_set_refreshing_and_evidence_reply_strips_status_only_fields()
-> Result<()> {
    use crate::service_progress::{WorkActivity, WorkPhase};
    use crate::service_records::JobKind;

    // Applying an exclusion (Configure) appears in airk_status without setting
    // state to Refreshing, and is omitted entirely from evidence replies.
    let mut source = watched();
    source.active = Some(RefreshJob {
        job_id: job(9),
        kind: Some(JobKind::Configure),
        work: None,
        phase: Some(WorkPhase::Preparing),
        activity: Some(WorkActivity::ApplyingExclusion),
        unit: None,
        can_stop: None,
        retry: None,
        processed: 120,
        total: Some(500),
        elapsed_ms: Some(15_000),
        unpaused_idle_ms: Some(1_000),
        stalled: false,
    });
    let status = derive(&input(source.clone()));
    assert_eq!(status.state, State::Current);
    assert_eq!(status.job, source.active);
    let evidence = status.clone().for_evidence_reply();
    assert_eq!(evidence.state, State::Current);
    assert_eq!(evidence.job, None);
    assert_eq!(evidence.failure, None);

    // An indexing pass sets Refreshing; evidence replies keep counts only for
    // files_read with a known total, and otherwise send (0, None) (Decision 196).
    let mut indexing = watched();
    indexing.active = Some(RefreshJob {
        job_id: job(10),
        kind: Some(JobKind::Reconcile),
        work: Some(crate::service_progress::JobWork::Indexing),
        phase: Some(WorkPhase::Extracting),
        activity: None,
        unit: Some(crate::service_progress::ProgressUnit::FilesRead),
        can_stop: Some(true),
        retry: Some(crate::service_progress::JobRetry::Automatic),
        processed: 42,
        total: Some(100),
        elapsed_ms: Some(25_000),
        unpaused_idle_ms: Some(500),
        stalled: false,
    });
    let status = derive(&input(indexing));
    assert_eq!(status.state, State::Refreshing);
    assert_eq!(status.job.and_then(|j| j.elapsed_ms), Some(25_000));
    let evidence = status.for_evidence_reply();
    assert_eq!(evidence.state, State::Refreshing);
    assert_eq!(
        evidence.job,
        Some(RefreshJob::simple(job(10), 42, Some(100)))
    );
    let encoded = serde_json::to_value(evidence.job.unwrap())?;
    assert_eq!(
        encoded,
        serde_json::json!({"job_id": job(10).to_string(), "processed": 42, "total": 100})
    );

    // Discovering / unknown total keeps Refreshing state and job_id, but drops count in evidence replies.
    let mut discovering = watched();
    discovering.active = Some(RefreshJob {
        job_id: job(11),
        kind: Some(JobKind::Index),
        work: Some(crate::service_progress::JobWork::Indexing),
        phase: Some(WorkPhase::Discovering),
        activity: None,
        unit: Some(crate::service_progress::ProgressUnit::FilesFound),
        can_stop: Some(true),
        retry: Some(crate::service_progress::JobRetry::Automatic),
        processed: 125,
        total: None,
        elapsed_ms: Some(4_000),
        unpaused_idle_ms: Some(100),
        stalled: false,
    });
    let disc_status = derive(&input(discovering));
    assert_eq!(disc_status.state, State::Refreshing);
    let disc_evidence = disc_status.for_evidence_reply();
    assert_eq!(disc_evidence.state, State::Refreshing);
    assert_eq!(
        disc_evidence.job,
        Some(RefreshJob::simple(job(11), 0, None))
    );
    Ok(())
}

#[test]
fn reconciliation_with_in_use_files_never_reports_current_and_decodes_1_10_2() -> Result<()> {
    // 1.10.2 JSON without `in_use_files` decodes cleanly and re-encodes identically.
    let v1102 = proof(5);
    let encoded = v1102.encode()?;
    assert!(!std::str::from_utf8(&encoded)?.contains("in_use_files"));
    assert_eq!(Reconciliation::decode(&encoded)?, v1102);

    // Held files prevent Current under native, polled, and unwatched modes.
    let mut held = proof(5);
    held.in_use_files = 2;
    let held_bytes = held.encode()?;
    assert!(std::str::from_utf8(&held_bytes)?.contains("\"in_use_files\":2"));
    assert_eq!(Reconciliation::decode(&held_bytes)?, held);

    for watch in [
        WatchEvidence::Native,
        WatchEvidence::Polled,
        WatchEvidence::Off,
    ] {
        let mut src = watched();
        src.watch = watch;
        let mut inp = input(src);
        inp.reconciliation = Some(held.clone());
        let report = derive(&inp);
        assert_ne!(report.state, State::Current, "watch={watch:?}");
        assert_eq!(report.state, State::Unknown, "watch={watch:?}");
        assert_eq!(report.reason, Some(Reason::FilesInUse), "watch={watch:?}");
    }

    // Changes detected + held files stays ChangesDetected with FilesInUse reason.
    let mut src = watched();
    src.reading.as_mut().unwrap().mark.changes = 21;
    let mut inp = input(src);
    inp.reconciliation = Some(held);
    let report = derive(&inp);
    assert_eq!(report.state, State::ChangesDetected);
    assert_eq!(report.reason, Some(Reason::FilesInUse));
    Ok(())
}

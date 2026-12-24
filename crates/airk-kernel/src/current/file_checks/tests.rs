// SPDX-License-Identifier: Apache-2.0
//! Daily full reads, the clock, and what a finished check stores. Every
//! expected time below is worked out by hand from the schedule.
use super::*;
use airk_core::identity::Sha256Digest;

const MINUTE: u64 = 60 * 1000;
const HOUR: u64 = 60 * MINUTE;
/// The service's automatic check period.
const CHECK: u64 = 5 * MINUTE;
/// Midnight, Unix time, of a day long after the epoch.
const BASE: u64 = 20_000 * DAY_MS;
/// A folder whose daily read is at 03:00, whose recovery delay is 20 min and
/// whose startup delay is 90 s.
const SCHEDULE: Schedule = Schedule {
    offset_ms: 3 * HOUR,
    recovery_ms: 20 * MINUTE,
    startup_ms: 90 * 1000,
};

fn record(full_read: Option<u64>, due: Option<u64>) -> FileChecks {
    FileChecks {
        version: 1,
        inputs: Sha256Digest::from_bytes([1; 32]),
        full_read_unix_ms: full_read,
        due_unix_ms: due,
        checked_unix_ms: None,
    }
}

/// Automatic checks every five minutes in `[from, to)`, keeping the record as
/// a complete check does and reopening it from its stored bytes each time, as
/// after a restart. Returns the start of every full read.
fn run(stored: &mut FileChecks, from: u64, to: u64) -> Vec<u64> {
    let mut reads = Vec::new();
    let mut now = from;
    while now < to {
        let reopened = FileChecks::decode(&stored.encode().expect("encode")).expect("decode");
        let decision = daily(now, Some(&reopened), SCHEDULE);
        *stored = FileChecks {
            full_read_unix_ms: if decision.read_all {
                Some(now)
            } else {
                reopened.full_read_unix_ms
            },
            due_unix_ms: if decision.read_all {
                None
            } else {
                decision.due_unix_ms
            },
            checked_unix_ms: Some(now),
            ..reopened
        };
        if decision.read_all {
            reads.push(now);
        }
        now += CHECK;
    }
    reads
}

#[test]
fn the_first_check_and_a_check_without_a_full_read_read_everything() {
    for checks in [None, Some(record(None, None))] {
        assert_eq!(
            daily(BASE, checks.as_ref(), SCHEDULE),
            Daily {
                read_all: true,
                due_unix_ms: None
            }
        );
    }
}

#[test]
fn the_daily_read_happens_at_the_folders_time_on_consecutive_days() {
    // Indexed at midnight of day 0; the first read on schedule is at 03:00.
    let mut stored = record(Some(BASE), None);
    assert_eq!(
        run(&mut stored, BASE + CHECK, BASE + 3 * DAY_MS),
        [
            BASE + 3 * HOUR,
            BASE + DAY_MS + 3 * HOUR,
            BASE + 2 * DAY_MS + 3 * HOUR,
        ]
    );
    assert_eq!(stored.due_unix_ms, None);
}

#[test]
fn missed_days_cost_one_recovery_read_then_the_next_scheduled_one() {
    // Read at 03:00 on day 0; the computer is off from 04:00 until 10:00 on
    // day 3, seven hours after that day's time.
    let mut stored = record(Some(BASE + 3 * HOUR), None);
    assert!(run(&mut stored, BASE + 3 * HOUR + CHECK, BASE + 4 * HOUR).is_empty());
    let woke = BASE + 3 * DAY_MS + 10 * HOUR;
    let first = daily(woke, Some(&stored), SCHEDULE);
    assert_eq!(
        first,
        Daily {
            read_all: false,
            due_unix_ms: Some(woke)
        },
        "the first check notices the missed read and waits for the delay"
    );
    assert_eq!(
        run(&mut stored, woke, BASE + 5 * DAY_MS),
        [woke + 20 * MINUTE, BASE + 4 * DAY_MS + 3 * HOUR],
        "one read for three missed days, then 03:00 again"
    );
}

#[test]
fn a_missed_read_noticed_before_a_restart_keeps_its_delay() {
    let woke = BASE + 3 * DAY_MS + 10 * HOUR;
    let noticed = record(Some(BASE + 3 * HOUR), Some(woke));
    // The service restarts 10 minutes later; the stored moment stands.
    let restarted = FileChecks::decode(&noticed.encode().expect("encode")).expect("decode");
    assert_eq!(
        daily(woke + 10 * MINUTE, Some(&restarted), SCHEDULE),
        Daily {
            read_all: false,
            due_unix_ms: Some(woke)
        }
    );
    assert!(daily(woke + 20 * MINUTE, Some(&restarted), SCHEDULE).read_all);
    // A moment before the last full read, or after now, is no such moment.
    for due in [BASE, woke + DAY_MS] {
        assert_eq!(
            daily(
                woke,
                Some(&record(Some(BASE + 3 * HOUR), Some(due))),
                SCHEDULE
            ),
            Daily {
                read_all: false,
                due_unix_ms: Some(woke)
            },
            "{due}"
        );
    }
}

#[test]
fn a_late_check_within_the_grace_reads_on_schedule() {
    let stored = record(Some(BASE + 3 * HOUR), None);
    let slot = BASE + DAY_MS + 3 * HOUR;
    assert!(daily(slot + GRACE_MS, Some(&stored), SCHEDULE).read_all);
    assert_eq!(
        daily(slot + GRACE_MS + 1, Some(&stored), SCHEDULE),
        Daily {
            read_all: false,
            due_unix_ms: Some(slot + GRACE_MS + 1)
        }
    );
    assert!(!daily(slot - 1, Some(&stored), SCHEDULE).read_all);
}

#[test]
fn a_clock_earlier_than_the_last_full_read_reads_everything() {
    let stored = record(Some(BASE + DAY_MS), None);
    assert!(daily(BASE, Some(&stored), SCHEDULE).read_all);
}

#[test]
fn folders_have_their_own_time_and_delay() {
    let schedules: Vec<_> = ["a", "b", "c", "d", "e", "f"]
        .into_iter()
        .map(Schedule::of)
        .collect();
    let times: std::collections::BTreeSet<_> = schedules
        .iter()
        .map(|schedule| schedule.offset_ms)
        .collect();
    assert!(times.len() > 1, "{schedules:?}");
    assert!(schedules.iter().all(|schedule| schedule.offset_ms < DAY_MS
        && schedule.recovery_ms < RECOVERY_MS
        && schedule.startup_ms < STARTUP_MS));
    let startups: std::collections::BTreeSet<_> = schedules
        .iter()
        .map(|schedule| schedule.startup_ms)
        .collect();
    assert!(startups.len() > 1, "{schedules:?}");
    assert_eq!(Schedule::of("a"), Schedule::of("a"));
    assert_eq!(SCHEDULE.slot_before(BASE + 3 * HOUR), Some(BASE + 3 * HOUR));
    assert_eq!(
        SCHEDULE.slot_before(BASE + 3 * HOUR - 1),
        Some(BASE - DAY_MS + 3 * HOUR)
    );
    assert_eq!(SCHEDULE.slot_before(HOUR), None, "before the first time");
}

#[test]
fn stored_values_count_only_while_the_clock_runs_on() {
    let start = (BASE, 50_000);
    let checked = FileChecks {
        checked_unix_ms: Some(BASE),
        ..record(Some(BASE), None)
    };
    let later = |wall: u64, monotonic: u64| (BASE + wall, 50_000 + monotonic);
    assert!(continuous(
        Some(&checked),
        Some(start),
        later(5 * MINUTE, 5 * MINUTE)
    ));
    // Asleep, or set forward: the wall clock ran on further than the
    // monotonic one, and a later step back by as much would go unseen.
    assert!(!continuous(
        Some(&checked),
        Some(start),
        later(10 * HOUR, 5 * MINUTE)
    ));
    // Ahead by one second exactly is within the allowance; more is not.
    assert!(continuous(
        Some(&checked),
        Some(start),
        later(5 * MINUTE + 1000, 5 * MINUTE)
    ));
    assert!(!continuous(
        Some(&checked),
        Some(start),
        later(5 * MINUTE + 1001, 5 * MINUTE)
    ));
    // Set back by one second exactly is within the allowance; more is not.
    assert!(continuous(
        Some(&checked),
        Some(start),
        later(5 * MINUTE - 1000, 5 * MINUTE)
    ));
    assert!(!continuous(
        Some(&checked),
        Some(start),
        later(5 * MINUTE - 1001, 5 * MINUTE)
    ));
    // No start seen by this process, as after a restart.
    assert!(!continuous(
        Some(&checked),
        None,
        later(5 * MINUTE, 5 * MINUTE)
    ));
    // The record names another start, or none.
    let other = FileChecks {
        checked_unix_ms: Some(BASE + 1),
        ..checked
    };
    assert!(!continuous(
        Some(&other),
        Some(start),
        later(5 * MINUTE, 5 * MINUTE)
    ));
    assert!(!continuous(
        Some(&record(Some(BASE), None)),
        Some(start),
        later(5 * MINUTE, 5 * MINUTE)
    ));
    assert!(!continuous(
        None,
        Some(start),
        later(5 * MINUTE, 5 * MINUTE)
    ));
    // A monotonic clock behind its recorded start is another clock.
    assert!(!continuous(
        Some(&checked),
        Some(start),
        (BASE + MINUTE, 49_999)
    ));
}

#[test]
fn only_a_check_that_opened_every_file_moves_the_anchor() {
    let stored = FileChecks {
        checked_unix_ms: Some(BASE),
        ..record(Some(BASE), None)
    };
    let opened_all = CheckedFiles::default();
    assert_eq!(
        anchor(&opened_all, Some(&stored), BASE + HOUR),
        Some(BASE + HOUR)
    );
    // A check that left a file unopened keeps the earlier anchor, so two
    // steps back of 0.6 s each add up to more than the allowance against it.
    let skipped = CheckedFiles {
        unopened_files: 1,
        ..Default::default()
    };
    assert_eq!(anchor(&skipped, Some(&stored), BASE + HOUR), Some(BASE));
    let start = (BASE, 0);
    let kept = FileChecks {
        checked_unix_ms: anchor(&skipped, Some(&stored), BASE + 5 * MINUTE - 600),
        ..stored
    };
    assert!(continuous(
        Some(&kept),
        Some(start),
        (BASE + 5 * MINUTE - 600, 5 * MINUTE)
    ));
    assert!(!continuous(
        Some(&kept),
        Some(start),
        (BASE + 10 * MINUTE - 1200, 10 * MINUTE)
    ));
    // A check whose clock went back keeps no anchor at all.
    let stepped = CheckedFiles {
        clock_stepped: true,
        ..Default::default()
    };
    assert_eq!(anchor(&stepped, Some(&stored), BASE + HOUR), None);
}

#[test]
fn after_a_restart_a_recorded_folder_waits_for_its_startup_delay() {
    let stored = record(Some(BASE), None);
    // No anchor in this process: wait until 90 s after the first check.
    assert!(startup_wait(Some(&stored), None, 0, SCHEDULE));
    assert!(startup_wait(Some(&stored), None, 89_999, SCHEDULE));
    assert!(!startup_wait(Some(&stored), None, 90_000, SCHEDULE));
    // A first index has no record and never waits.
    assert!(!startup_wait(None, None, 0, SCHEDULE));
    // A folder this process already checked does not wait.
    assert!(!startup_wait(Some(&stored), Some((BASE, 0)), 0, SCHEDULE));
}

fn file(size: u64) -> FileStamp {
    FileStamp {
        values: FileValues {
            size,
            modified_ns: 1,
            changed_ns: 2,
            identity: [3; IDENTITY_BYTES],
        },
        rules: Sha256Digest::from_bytes([4; 32]),
    }
}

fn refusal(reason: &str, size: u64) -> Refusal {
    Refusal {
        cause: RefusalCause::Format,
        reason: reason.into(),
        stamp: file(size),
    }
}

fn stored_refusal(reason: &str, size: u64) -> airk_store::index::Refusal {
    airk_store::index::Refusal {
        cause: "format".into(),
        reason: reason.into(),
        stat: stat(&file(size)),
    }
}

fn checked(inputs: u8) -> CheckedFiles {
    CheckedFiles {
        inputs: Some(Sha256Digest::from_bytes([inputs; 32])),
        opened: BTreeMap::from([
            ("a.rs".to_owned(), Some(file(1))),
            ("recent.rs".to_owned(), None),
        ]),
        refused: BTreeMap::from([
            ("logo.png".to_owned(), refusal("binary data", 9)),
            ("new.png".to_owned(), refusal("binary data", 8)),
            ("same.png".to_owned(), refusal("binary data", 7)),
        ]),
        opened_files: 2,
        unopened_files: 5,
        ..Default::default()
    }
}

fn stored(checks: FileChecks) -> StoredFiles {
    StoredFiles {
        checks: Some(checks),
        stats: BTreeMap::new(),
        refusals: BTreeMap::from([
            ("gone.png".to_owned(), stored_refusal("binary data", 6)),
            ("logo.png".to_owned(), stored_refusal("NUL byte", 9)),
            ("same.png".to_owned(), stored_refusal("binary data", 7)),
        ]),
    }
}

fn finished<'a>(
    checked: &'a CheckedFiles,
    stored: &'a StoredFiles,
    complete: bool,
    skipping: bool,
) -> Finished<'a> {
    Finished {
        checked,
        stored,
        complete,
        skipping,
        daily: Daily {
            read_all: false,
            due_unix_ms: Some(77),
        },
        started_unix_ms: 500,
        produced: true,
    }
}

#[test]
fn a_complete_check_replaces_the_record_and_writes_changed_refusals_only() {
    let stored = stored(FileChecks {
        checked_unix_ms: Some(90),
        ..record(Some(100), None)
    });
    // It left five files unopened, so the clock is still measured against the
    // start of the earlier check.
    let scan = checked(1);
    let written = observed(finished(&scan, &stored, true, true));
    assert_eq!(
        written.checks,
        Some(FileChecks {
            due_unix_ms: Some(77),
            checked_unix_ms: Some(90),
            ..record(Some(100), None)
        }),
        "a check that could skip keeps the date of the last full read"
    );
    assert_eq!(
        written.stats,
        vec![
            ("a.rs".to_owned(), Some(stat(&file(1)))),
            ("recent.rs".to_owned(), None),
        ]
    );
    assert_eq!(
        written.refusals,
        vec![
            ("gone.png".to_owned(), None),
            (
                "logo.png".to_owned(),
                Some(stored_refusal("binary data", 9))
            ),
            ("new.png".to_owned(), Some(stored_refusal("binary data", 8))),
        ],
        "forgotten, changed and new refusals; the unchanged one is not written"
    );
    assert!(written.produced);
    // Without skipping, or under other inputs, it is a full read.
    for (skipping, inputs) in [(false, 1), (true, 2)] {
        let scan = CheckedFiles {
            unopened_files: 0,
            ..checked(inputs)
        };
        let full = observed(finished(&scan, &stored, true, skipping))
            .checks
            .expect("record");
        assert_eq!(
            (
                full.full_read_unix_ms,
                full.due_unix_ms,
                full.checked_unix_ms
            ),
            (Some(500), None, Some(500))
        );
        assert_eq!(full.inputs, Sha256Digest::from_bytes([inputs; 32]));
    }
}

#[test]
fn a_clock_set_back_during_the_check_leaves_no_full_read_standing() {
    let stored = stored(FileChecks {
        checked_unix_ms: Some(90),
        ..record(Some(100), None)
    });
    for (skipping, unopened_files) in [(false, 0), (true, 5)] {
        let scan = CheckedFiles {
            clock_stepped: true,
            unopened_files,
            ..checked(1)
        };
        let record = observed(finished(&scan, &stored, true, skipping))
            .checks
            .expect("record");
        assert_eq!(
            (
                record.full_read_unix_ms,
                record.due_unix_ms,
                record.checked_unix_ms
            ),
            (None, None, None),
            "the next check reads every file"
        );
        assert!(daily(600, Some(&record), SCHEDULE).read_all);
    }
}

#[test]
fn a_narrower_scan_keeps_values_only_under_the_stored_inputs() {
    let stored = stored(record(Some(100), None));
    let same = checked(1);
    let kept = observed(finished(&same, &stored, false, false));
    assert!(kept.checks.is_none() && kept.refusals.is_empty());
    assert_eq!(kept.stats[0].1, Some(stat(&file(1))));
    let other = checked(2);
    let cleared = observed(finished(&other, &stored, false, false));
    assert!(cleared.stats.iter().all(|(_, stat)| stat.is_none()));
    // Without file checks, as for a local index, only the producer is written.
    let without = CheckedFiles::default();
    let nothing = observed(finished(&without, &stored, true, true));
    assert!(nothing.checks.is_none() && nothing.stats.is_empty() && nothing.refusals.is_empty());
    assert!(nothing.produced);
    let not_produced = observed(Finished {
        produced: false,
        ..finished(&without, &stored, true, true)
    });
    assert!(!not_produced.produced);
}

#[test]
fn stored_values_of_another_shape_are_left_out() {
    let good = stat(&file(4));
    let stored = StoredFiles {
        checks: None,
        stats: BTreeMap::from([
            ("a.rs".to_owned(), good.clone()),
            (
                "short.rs".to_owned(),
                FileStat {
                    file_id: vec![1; 8],
                    ..good.clone()
                },
            ),
        ]),
        refusals: BTreeMap::from([
            ("logo.png".to_owned(), stored_refusal("binary", 4)),
            (
                "deck.pptx".to_owned(),
                airk_store::index::Refusal {
                    cause: "limit".into(),
                    ..stored_refusal("PPTX exceeds 512 slides", 4)
                },
            ),
        ]),
    };
    let (entries, refused) = scan_values(&stored);
    assert_eq!(entries.keys().collect::<Vec<_>>(), ["a.rs"]);
    assert_eq!(
        refused.keys().collect::<Vec<_>>(),
        ["logo.png"],
        "only a refusal of the format is remembered"
    );
    assert_eq!(entries["a.rs"], file(4));
}

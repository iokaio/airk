// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::identity::Incarnation;
use tempfile::TempDir;

fn day(text: &str) -> UtcDay {
    text.parse().unwrap()
}

fn folder(byte: u8) -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn file(root: &TempDir) -> AgentUsageFile {
    AgentUsageFile::new(root.path().canonicalize().unwrap())
}

fn root() -> TempDir {
    tempfile::tempdir().unwrap()
}

/// One finished search of Codex in `folders`, as the service counts it.
fn search(on: &str, folders: &[u8]) -> Batch {
    let mut batch = Batch::default();
    let rows = std::iter::once(None).chain(folders.iter().map(|byte| Some(folder(*byte))));
    for folder in rows {
        batch.counted.insert(
            CallKey {
                day: day(on),
                agent: ClientFamily::Codex,
                tool: "search".into(),
                folder,
            },
            Calls {
                calls: 1,
                failed: 0,
            },
        );
    }
    batch
}

fn purge(byte: u8) -> Batch {
    Batch {
        purged: [folder(byte)].into(),
        ..Batch::default()
    }
}

/// The calls of the 7 and of the 30 days, in all and in one folder.
fn calls(stored: &Stored, of: Option<u8>) -> [u64; 2] {
    let row = (
        ClientFamily::Codex,
        "search".to_owned(),
        of.map(self::folder),
    );
    [0, 1].map(|at| stored.periods[at].get(&row).map_or(0, |calls| calls.calls))
}

fn failure(outcome: Outcome<()>) -> Option<ErrorCode> {
    match outcome {
        Err(UsageFault::Failed(error)) => error
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        other => panic!("no failed save: {other:?}"),
    }
}

/// Damage the pages after the first, as a bad disk does.
fn damage(root: &TempDir) -> Vec<u8> {
    let path = root.path().join(DATABASE);
    let mut bytes = fs::read(&path).unwrap();
    for byte in &mut bytes[4096..] {
        *byte = 0x5a;
    }
    fs::write(&path, &bytes).unwrap();
    bytes
}

#[test]
fn a_call_to_three_folders_is_one_call_and_one_in_each_folder() {
    let root = root();
    let file = file(&root);
    let today = day("2026-12-21");
    let mut batch = search("2026-12-21", &[1, 2, 3]);
    for calls in batch.counted.values_mut() {
        calls.failed = 1;
    }
    file.save(today, &batch).unwrap();
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    let stored = file.read(today).unwrap();
    assert_eq!(calls(&stored, None), [2, 2]);
    assert_eq!([1, 2, 3].map(|id| calls(&stored, Some(id))[0]), [2, 1, 1]);
    let failed: Vec<_> = stored.periods[0].values().map(|row| row.failed).collect();
    assert_eq!(failed, [1; 4]);
    assert_eq!(stored.incomplete, None);
    // What is not saved yet is added the same way.
    let mut stored = stored;
    stored.include(&search("2026-12-10", &[1]).counted, today);
    assert_eq!(calls(&stored, None), [2, 2], "it is before the first day");
    stored.include(&search("2026-12-21", &[2]).counted, today);
    assert_eq!(calls(&stored, Some(2)), [2, 2]);
}

#[test]
fn a_count_ends_after_thirty_days_and_a_quiet_day_is_covered() {
    let root = root();
    let file = file(&root);
    for on in ["2026-11-21", "2026-11-22", "2026-12-14", "2026-12-15"] {
        file.save(day(on), &search(on, &[1])).unwrap();
    }
    let today = day("2026-12-21");
    let stored = file.read(today).unwrap();
    assert_eq!(calls(&stored, Some(1)), [1, 3]);
    assert_eq!(stored.first_day, day("2026-11-22"));
    // A day without a call ends the old counts too.
    file.save(today, &Batch::default()).unwrap();
    let db = Connection::open(root.path().join(DATABASE)).unwrap();
    let oldest: u32 = db
        .query_row("SELECT min(day) FROM calls", [], |row| row.get(0))
        .unwrap();
    assert_eq!(oldest, day("2026-11-22").number());

    // Three days since the first start, and nobody called on two of them.
    let young = self::root();
    let file = self::file(&young);
    file.save(day("2026-12-19"), &Batch::default()).unwrap();
    file.save(today, &search("2026-12-21", &[])).unwrap();
    let stored = file.read(today).unwrap();
    assert_eq!(stored.first_day, day("2026-12-19"));
    assert_eq!(calls(&stored, None), [1, 1]);
}

#[test]
fn a_clock_that_jumps_back_over_midnight_loses_nothing() {
    let root = root();
    let file = file(&root);
    let (before, after) = (day("2026-12-20"), day("2026-12-21"));
    file.save(before, &search("2026-12-20", &[1])).unwrap();
    file.save(after, &search("2026-12-21", &[1])).unwrap();
    // One batch can hold both days.
    let mut both = search("2026-12-21", &[1]);
    both.counted.extend(search("2026-12-20", &[1]).counted);
    file.save(before, &both).unwrap();
    assert_eq!(calls(&file.read(before).unwrap(), Some(1)), [2, 2]);
    assert_eq!(calls(&file.read(after).unwrap(), Some(1)), [4, 4]);
}

#[test]
fn a_clock_that_was_years_ahead_leaves_no_count_and_no_claim() {
    let root = root();
    let file = file(&root);
    let (today, wrong) = (day("2026-12-21"), day("2031-01-01"));
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    file.save(wrong, &search("2031-01-01", &[1])).unwrap();
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    let stored = file.read(today).unwrap();
    // The wrong clock ended the earlier counts, and the coverage says so.
    assert_eq!(calls(&stored, Some(1)), [1, 1]);
    assert_eq!(stored.first_day, today);
    assert_eq!(file.read(wrong).unwrap().periods, <[Period; 2]>::default());
}

#[test]
fn a_purge_deletes_the_folders_counts_and_keeps_the_agents_total() {
    let root = root();
    let file = file(&root);
    let today = day("2026-12-21");
    file.save(today, &search("2026-12-21", &[1, 2])).unwrap();
    // The purge also ends what the same batch brings.
    let mut batch = purge(1);
    batch.counted = search("2026-12-21", &[1]).counted;
    file.save(today, &batch).unwrap();
    let stored = file.read(today).unwrap();
    assert_eq!(calls(&stored, Some(1)), [0, 0]);
    assert_eq!(calls(&stored, Some(2)), [1, 1]);
    assert_eq!(calls(&stored, None), [2, 2]);
    let bytes = fs::read(root.path().join(DATABASE)).unwrap();
    let id = folder(1).to_string();
    assert!(!bytes.windows(id.len()).any(|part| part == id.as_bytes()));
}

#[test]
fn a_damaged_database_is_set_aside_and_counting_goes_on() {
    let root = root();
    let file = file(&root);
    let copy = root.path().join(DAMAGED);
    let yesterday = day("2026-12-20");
    let today = day("2026-12-21");
    file.save(yesterday, &search("2026-12-20", &[1])).unwrap();
    let first = damage(&root);
    fs::write(suffixed(&root.path().join(DATABASE), JOURNAL), b"left").unwrap();
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), first);
    let stored = file.read(today).unwrap();
    assert_eq!(calls(&stored, Some(1)), [1, 1]);
    assert_eq!(stored.first_day, today);
    assert_eq!(stored.incomplete, Some(UsageLoss::FileReplaced));

    // A read finds the damage as well, and there is only ever one copy.
    file.save(today, &search("2026-12-21", &[2, 3])).unwrap();
    let second = damage(&root);
    assert_ne!(first, second);
    let stored = file.read(today).unwrap();
    assert_eq!(calls(&stored, None), [0, 0]);
    assert_eq!(stored.incomplete, Some(UsageLoss::FileReplaced));
    assert_eq!(fs::read(&copy).unwrap(), second);
    let mut names: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, [DAMAGED, DATABASE]);

    // The copy holds counts of folders, so a purge ends it.
    file.save(today, &purge(2)).unwrap();
    assert!(!copy.exists());
}

#[test]
fn a_text_file_in_the_databases_place_is_damage_and_an_empty_one_is_none() {
    for (bytes, loss) in [
        (&b"no database at all, but long enough for its header to be read by SQLite. It has more than one hundred bytes."[..], Some(UsageLoss::FileReplaced)),
        (b"", None),
    ] {
        let root = root();
        fs::write(root.path().join(DATABASE), bytes).unwrap();
        let file = file(&root);
        let today = day("2026-12-21");
        file.save(today, &search("2026-12-21", &[])).unwrap();
        let stored = file.read(today).unwrap();
        assert_eq!((calls(&stored, None), stored.incomplete), ([1, 1], loss));
    }
}

#[test]
fn a_damaged_copy_ends_after_thirty_days() {
    let root = root();
    let file = file(&root);
    let written =
        UtcDay::from_unix_ms(u64::try_from(UNIX_EPOCH.elapsed().unwrap().as_millis()).unwrap());
    file.save(written, &Batch::default()).unwrap();
    damage(&root);
    file.save(written, &Batch::default()).unwrap();
    let copy = root.path().join(DAMAGED);
    let later = |days| UtcDay::from_number(written.number() + days);
    file.save(later(28), &Batch::default()).unwrap();
    assert!(copy.exists());
    file.save(later(31), &Batch::default()).unwrap();
    assert!(!copy.exists());
}

#[test]
fn a_damaged_copy_expires_when_the_clock_returns_from_the_future() {
    let root = root();
    let file = file(&root);
    let future = day("2036-12-21");
    let today = day("2026-12-21");
    file.save(future, &Batch::default()).unwrap();
    damage(&root);
    let timestamp = UNIX_EPOCH + Duration::from_secs(u64::from(future.number()) * 86_400);
    fs::File::options()
        .write(true)
        .open(root.path().join(DATABASE))
        .unwrap()
        .set_modified(timestamp)
        .unwrap();
    file.save(future, &Batch::default()).unwrap();
    let copy = root.path().join(DAMAGED);
    assert!(copy.exists());
    file.save(today, &Batch::default()).unwrap();
    assert!(!copy.exists());
}

#[test]
fn a_database_of_another_version_stays_as_it_is() {
    let another = "CREATE TABLE label(name TEXT NOT NULL, first_day INTEGER NOT NULL); \
                   INSERT INTO label VALUES('airk.agent-usage/2',20000);";
    for tables in [
        another,
        "CREATE TABLE label(version TEXT);",
        "PRAGMA user_version=9;",
    ] {
        let root = root();
        let path = root.path().join(DATABASE);
        Connection::open(&path)
            .unwrap()
            .execute_batch(tables)
            .unwrap();
        let before = fs::read(&path).unwrap();
        let file = file(&root);
        let today = day("2026-12-21");
        assert!(matches!(
            file.save(today, &search("2026-12-21", &[1])),
            Err(UsageFault::OtherVersion)
        ));
        assert!(matches!(file.read(today), Err(UsageFault::OtherVersion)));
        assert_eq!(fs::read(&path).unwrap(), before, "{tables}");
        assert!(!root.path().join(DAMAGED).exists());
    }
}

#[test]
fn a_later_sqlite_header_is_preserved_before_opening_the_database() {
    let root = root();
    let path = root.path().join(DATABASE);
    let file = file(&root);
    let today = day("2026-12-21");
    file.save(today, &Batch::default()).unwrap();
    let mut bytes = fs::read(&path).unwrap();
    bytes[18..20].copy_from_slice(&[3, 3]);
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(file.read(today), Err(UsageFault::OtherVersion)));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(!root.path().join(DAMAGED).exists());
}

#[test]
fn another_versions_uncheckpointed_database_and_sidecars_are_untouched() {
    let creating = root();
    let original = creating.path().join(DATABASE);
    let writer = Connection::open(&original).unwrap();
    writer
        .execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
         CREATE TABLE label(name TEXT NOT NULL, first_day INTEGER NOT NULL);
         INSERT INTO label VALUES('airk.agent-usage/2',20000);",
        )
        .unwrap();

    for suffixes in [&["", "-wal", "-shm"][..], &["", "-wal"][..]] {
        let saved = root();
        let path = saved.path().join(DATABASE);
        let before: BTreeMap<_, _> = suffixes
            .iter()
            .map(|suffix| {
                let bytes = fs::read(suffixed(&original, suffix)).unwrap();
                fs::write(suffixed(&path, suffix), &bytes).unwrap();
                (*suffix, bytes)
            })
            .collect();
        let file = file(&saved);
        let today = day("2026-12-21");
        assert!(matches!(
            file.save(today, &search("2026-12-21", &[1])),
            Err(UsageFault::OtherVersion)
        ));
        assert!(matches!(file.read(today), Err(UsageFault::OtherVersion)));
        for suffix in ["", "-wal", "-shm", JOURNAL] {
            let found = fs::read(suffixed(&path, suffix));
            if let Some(bytes) = before.get(suffix) {
                assert_eq!(&found.unwrap(), bytes, "changed sidecar {suffix}");
            } else {
                assert_eq!(found.unwrap_err().kind(), io::ErrorKind::NotFound);
            }
        }
        assert!(!saved.path().join(DAMAGED).exists());
    }
}

#[test]
fn an_aliased_rollback_journal_is_refused_before_recovery() {
    let root = root();
    let file = file(&root);
    let today = day("2026-12-21");
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    let path = root.path().join(DATABASE);
    let before = fs::read(&path).unwrap();
    let journal = suffixed(&path, JOURNAL);
    fs::write(&journal, b"retained").unwrap();
    fs::hard_link(&journal, root.path().join("other")).unwrap();
    assert!(matches!(
        file.save(today, &Batch::default()),
        Err(UsageFault::Failed(_))
    ));
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(fs::read(journal).unwrap(), b"retained");
}

#[test]
fn a_locked_database_refuses_a_batch_whole_and_is_not_damaged() {
    let root = root();
    let file = file(&root);
    let today = day("2026-12-21");
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    let other = Connection::open(root.path().join(DATABASE)).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let refused = file.save(today, &search("2026-12-21", &[1]));
    assert_eq!(failure(refused), Some(ErrorCode::DatabaseBusy));
    assert!(matches!(file.read(today), Err(UsageFault::Failed(_))));
    other.execute_batch("COMMIT").unwrap();
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    assert_eq!(calls(&file.read(today).unwrap(), Some(1)), [2, 2]);
    assert!(!root.path().join(DAMAGED).exists());
}

#[test]
fn a_full_disk_refuses_a_batch_whole_and_the_same_batch_fits_later() {
    let root = root();
    let file = file(&root);
    let today = day("2026-12-21");
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    let mut large = Batch::default();
    for byte in 0..=255 {
        large.counted.extend(search("2026-12-21", &[byte]).counted);
    }
    file.pages.set(Some(5));
    let refused = file.save(today, &large);
    assert_eq!(failure(refused), Some(ErrorCode::DiskFull));
    let stored = file.read(today).unwrap();
    assert_eq!(calls(&stored, None), [1, 1]);
    assert_eq!(stored.periods[0].len(), 2);
    file.pages.set(None);
    file.save(today, &large).unwrap();
    let stored = file.read(today).unwrap();
    assert_eq!(
        (calls(&stored, None), calls(&stored, Some(1))),
        ([2, 2], [2, 2])
    );
    assert_eq!(stored.periods[0].len(), 257);
}

/// The files as they are when the service is ended during a write: the database
/// is half changed, and the journal has what was there before.
#[test]
fn a_stop_during_a_write_leaves_the_counts_before_it() {
    let running = root();
    let file = file(&running);
    let today = day("2026-12-21");
    let mut before = Batch::default();
    for byte in 0..=255 {
        before.counted.extend(search("2026-12-21", &[byte]).counted);
    }
    file.save(today, &before).unwrap();
    let kept = file.read(today).unwrap();

    let path = running.path().join(DATABASE);
    let committed = fs::read(&path).unwrap();
    let mut writer = Connection::open(&path).unwrap();
    writer
        .execute_batch("PRAGMA cache_size=1; PRAGMA cache_spill=1;")
        .unwrap();
    let write = writer.transaction().unwrap();
    write.execute("UPDATE calls SET calls=calls+7", []).unwrap();
    let ended = root();
    for suffix in ["", JOURNAL] {
        fs::copy(
            suffixed(&path, suffix),
            suffixed(&ended.path().join(DATABASE), suffix),
        )
        .unwrap();
    }
    assert_ne!(
        fs::read(ended.path().join(DATABASE)).unwrap(),
        committed,
        "the write had begun"
    );
    let file = self::file(&ended);
    assert_eq!(file.read(today).unwrap(), kept);
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    assert_eq!(calls(&file.read(today).unwrap(), Some(1)), [2, 2]);
}

#[test]
fn a_day_whose_counts_were_given_up_says_so_until_it_ends() {
    let root = root();
    let file = file(&root);
    let lost = Batch {
        lost: [day("2026-12-01")].into(),
        ..Batch::default()
    };
    file.save(day("2026-12-01"), &lost).unwrap();
    let said = |on: &str| file.read(day(on)).unwrap().incomplete;
    assert_eq!(said("2026-12-30"), Some(UsageLoss::NotSaved));
    assert_eq!(said("2026-12-31"), None);
}

#[test]
fn a_count_stops_at_the_largest_exact_number() {
    let root = root();
    let file = file(&root);
    let today = day("2026-12-21");
    let mut batch = search("2026-12-21", &[]);
    for calls in batch.counted.values_mut() {
        *calls = Calls {
            calls: u64::MAX,
            failed: u64::MAX,
        };
    }
    file.save(today, &batch).unwrap();
    file.save(today, &batch).unwrap();
    assert_eq!(calls(&file.read(today).unwrap(), None), [MAX_CALLS; 2]);
}

/// Another name of the file could show or change the counts outside the private
/// folder.
#[test]
fn a_file_with_a_second_name_is_refused_and_stays() {
    let root = root();
    let file = file(&root);
    let today = day("2026-12-21");
    file.save(today, &search("2026-12-21", &[1])).unwrap();
    let path = root.path().join(DATABASE);
    let before = fs::read(&path).unwrap();
    let other = root.path().join("other");
    fs::hard_link(&path, &other).unwrap();
    let refused = file.save(today, &search("2026-12-21", &[1]));
    assert!(matches!(refused, Err(UsageFault::Failed(_))));
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::remove_file(other).unwrap();
    assert_eq!(calls(&file.read(today).unwrap(), None), [1, 1]);
}

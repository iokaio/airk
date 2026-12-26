// SPDX-License-Identifier: Apache-2.0
//! Automatic checks through the kernel with injected file values and clocks
//! (Decision 186): a clock set back after a skip, the anchor, the producer
//! gate, the quota for what a check writes about its files, and the startup
//! delay. Every expected value is worked out by hand from the script.
use super::{Step, observing_steps, with_file_values};
use crate::{
    Kernel, RefreshRequest,
    current::{
        StartupWait,
        file_checks::{DAY_MS, STARTUP_MS, Schedule, forget_start, last_start},
    },
};
use airk_core::{identity::RevisionToken, index_freshness::Reconciliation};
use airk_ingest::file_checks::{
    ClockStepped, FileValues, IDENTITY_BYTES, Observation, ValueSource,
};
use anyhow::{Context, Result};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
    rc::Rc,
};

const MS: i64 = 1_000_000;
const SECOND: i64 = 1_000 * MS;
const MINUTE: i64 = 60 * SECOND;
/// A file that the extractor refuses for its format, so a refusal is stored.
const BINARY: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0, 0x00];

/// File values and clocks that a test sets. Every file has the same old
/// modification time unless the test names another; its identity follows
/// from its name and its size is the real one.
struct Fake {
    wall_ns: i64,
    monotonic_ns: i64,
    /// Readings of the wall clock in the current check. The kernel reads it
    /// first, at the start that the scan also measures from, and the scan
    /// second, at its end.
    readings: usize,
    /// At this reading of the wall clock, move it by this much.
    step: Option<(usize, i64)>,
    old_ns: i64,
    modified: BTreeMap<String, i64>,
    /// Readings of each file's values in the current check. A file left
    /// unopened is read once, by its probe; an opened file at least twice,
    /// before and after its content.
    reads: BTreeMap<String, usize>,
}

impl ValueSource for Fake {
    fn file(&mut self, file: &File, path: &Path) -> Observation {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        let Ok(metadata) = file.metadata() else {
            return Observation::Unreliable;
        };
        *self.reads.entry(name.clone()).or_default() += 1;
        let modified = self.modified.get(&name).copied().unwrap_or(self.old_ns);
        let digest = airk_core::identity::framed_digest(b"test-identity", &[name.as_bytes()]);
        let mut identity = [0; IDENTITY_BYTES];
        identity.copy_from_slice(&digest.as_bytes()[..IDENTITY_BYTES]);
        Observation::Reliable(FileValues {
            size: metadata.len(),
            modified_ns: modified,
            changed_ns: modified,
            identity,
        })
    }
    fn now_unix_ns(&mut self) -> i64 {
        self.readings += 1;
        if let Some((reading, by)) = self.step
            && reading == self.readings
        {
            self.wall_ns += by;
            self.step = None;
        }
        self.wall_ns
    }
    fn elapsed_ns(&mut self) -> i64 {
        self.monotonic_ns
    }
}

struct Folder {
    _directory: tempfile::TempDir,
    root: PathBuf,
    collection: String,
    kernel: Kernel,
    fake: Rc<RefCell<Fake>>,
}

impl Folder {
    /// A service folder whose clocks start one hour after its daily full read
    /// and ten minutes after the process started, past every startup delay.
    fn new(collection: &str, files: &[(String, Vec<u8>)]) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("source");
        let data = directory.path().join("data");
        std::fs::create_dir(&root)?;
        std::fs::create_dir(&data)?;
        for (name, bytes) in files {
            std::fs::write(root.join(name), bytes)?;
        }
        let (root, data) = (root.canonicalize()?, data.canonicalize()?);
        let kernel = Kernel::open_service_collection(&root, Some(data), collection)?;
        let start_ms = 20_000 * DAY_MS + Schedule::of(collection).offset_ms + 60 * 60 * 1000;
        let wall_ns = i64::try_from(start_ms)? * MS;
        Ok(Self {
            _directory: directory,
            root,
            collection: collection.into(),
            kernel,
            fake: Rc::new(RefCell::new(Fake {
                wall_ns,
                monotonic_ns: 10 * MINUTE,
                readings: 0,
                step: None,
                old_ns: wall_ns - 60 * MINUTE,
                modified: BTreeMap::new(),
                reads: BTreeMap::new(),
            })),
        })
    }

    fn text(names: &[&str]) -> Vec<(String, Vec<u8>)> {
        names
            .iter()
            .map(|name| ((*name).to_owned(), format!("{name} text\n").into_bytes()))
            .collect()
    }

    fn values(&self) -> Rc<RefCell<dyn ValueSource>> {
        self.fake.clone()
    }

    fn start(&self) {
        let mut fake = self.fake.borrow_mut();
        fake.readings = 0;
        fake.reads.clear();
    }

    /// One automatic check, as the service runs it.
    fn check(&self) -> Result<airk_ingest::IndexReport> {
        self.start();
        with_file_values(self.values(), || self.kernel.index_service_sources())
    }

    /// One refresh that someone asked for.
    fn refresh(&self) -> Result<()> {
        self.start();
        with_file_values(self.values(), || {
            self.kernel.refresh_service_sources(RefreshRequest {
                explicit: true,
                ..Default::default()
            })
        })?;
        Ok(())
    }

    /// Both clocks run on by `by`.
    fn later(&self, by: i64) {
        let mut fake = self.fake.borrow_mut();
        fake.wall_ns += by;
        fake.monotonic_ns += by;
    }

    fn wall_ms(&self) -> u64 {
        u64::try_from(self.fake.borrow().wall_ns / MS).unwrap_or(0)
    }

    /// Save `name` again with `text`, ten seconds ago by the wall clock.
    fn save(&self, name: &str, text: &str) -> Result<()> {
        std::fs::write(self.root.join(name), text)?;
        let mut fake = self.fake.borrow_mut();
        let at = fake.wall_ns - 10 * SECOND;
        fake.modified.insert(name.into(), at);
        Ok(())
    }

    /// The files whose content the last check read.
    fn opened(&self) -> Vec<String> {
        let fake = self.fake.borrow();
        fake.reads
            .iter()
            .filter(|(_, reads)| **reads >= 2)
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn unopened(&self) -> Vec<String> {
        let fake = self.fake.borrow();
        fake.reads
            .iter()
            .filter(|(_, reads)| **reads == 1)
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn publication(&self) -> Result<RevisionToken> {
        Ok(crate::current::runtime::revision(
            self.kernel.current_reader()?.token()?,
        ))
    }

    fn reconciliation(&self) -> Result<Option<Reconciliation>> {
        self.kernel.current_reader()?.reconciliation()
    }

    fn stored(&self) -> Result<airk_store::current::file_checks::StoredFiles> {
        self.kernel.store.plain_read()?.stored_files()
    }

    fn database(&self) -> PathBuf {
        self.kernel
            .store
            .directory()
            .join(airk_store::index::DATABASE_FILE)
    }

    fn producer(&self) -> Result<Vec<u8>> {
        Ok(rusqlite::Connection::open(self.database())?.query_row(
            "SELECT value FROM meta WHERE key='producer'",
            [],
            |row| row.get(0),
        )?)
    }

    fn set_producer(&self, producer: &[u8]) -> Result<()> {
        rusqlite::Connection::open(self.database())?.execute(
            "UPDATE meta SET value=?1 WHERE key='producer'",
            [producer.to_vec()],
        )?;
        Ok(())
    }

    fn anchor(&self) -> Option<(u64, u64)> {
        last_start(self.kernel.store.directory())
    }

    /// The service started again: this process has no anchor for the folder.
    fn restart(&self) {
        forget_start(self.kernel.store.directory());
    }
}

/// A check that left a file unopened and then found the wall clock set back
/// supports nothing: it fails, the earlier record stays, and the anchor does
/// not move. The next check reads every file.
#[test]
fn a_clock_set_back_after_a_skip_fails_the_check() -> Result<()> {
    let folder = Folder::new("clock", &Folder::text(&["a.txt", "b.txt"]))?;
    folder.check()?;
    assert_eq!(folder.opened(), ["a.txt", "b.txt"], "the first index");
    let before = folder.reconciliation()?.context("the first check")?;
    let anchor = folder.anchor().context("the first check is the anchor")?;

    folder.later(5 * MINUTE);
    folder.save("b.txt", "b.txt TEXT\n")?;
    // The second reading of the wall clock, at the scan's end, is 2 s back.
    // Before r3 the scan read its own start after the kernel's; a step
    // between the two went unseen.
    folder.fake.borrow_mut().step = Some((2, -2 * SECOND));
    let error = folder.check().expect_err("the clock went back");
    assert!(error.is::<ClockStepped>(), "{error:#}");
    assert_eq!(folder.unopened(), ["a.txt"]);
    assert_eq!(folder.opened(), ["b.txt"]);
    assert_eq!(folder.reconciliation()?, Some(before));
    assert_eq!(folder.anchor(), Some(anchor));

    // The wall clock now trails the anchor by 2 s, more than the allowance.
    folder.later(5 * MINUTE);
    folder.check()?;
    assert_eq!(folder.opened(), ["a.txt", "b.txt"]);
    Ok(())
}

/// Only a check that opened every file moves the anchor. Two steps back of
/// 0.6 s each, at checks that left a file unopened, add up to more than the
/// 1 s allowance against the anchor.
#[test]
fn a_check_that_leaves_a_file_unopened_keeps_the_anchor() -> Result<()> {
    let folder = Folder::new("anchor", &Folder::text(&["a.txt", "b.txt"]))?;
    folder.check()?;
    let anchor = folder.anchor().context("the first check is the anchor")?;
    let anchored = |folder: &Folder| -> Result<Option<u64>> {
        Ok(folder.stored()?.checks.context("a record")?.checked_unix_ms)
    };
    assert_eq!(anchored(&folder)?, Some(anchor.0));

    folder.later(5 * MINUTE);
    folder.save("b.txt", "b.txt TEXT\n")?;
    folder.check()?;
    assert_eq!(folder.unopened(), ["a.txt"]);
    assert_eq!(folder.anchor(), Some(anchor));
    assert_eq!(anchored(&folder)?, Some(anchor.0));

    // Set back 0.6 s: within the allowance against the anchor.
    folder.later(5 * MINUTE);
    folder.fake.borrow_mut().wall_ns -= 600 * MS;
    folder.check()?;
    assert_eq!(folder.unopened(), ["a.txt", "b.txt"]);
    assert_eq!(folder.anchor(), Some(anchor));

    // Another 0.6 s: 1.2 s against the anchor. Every file is read, and that
    // check is the new anchor.
    folder.later(5 * MINUTE);
    folder.fake.borrow_mut().wall_ns -= 600 * MS;
    folder.check()?;
    assert_eq!(folder.opened(), ["a.txt", "b.txt"]);
    let moved = folder.anchor().context("a new anchor")?;
    assert_eq!(moved.0, folder.wall_ms());
    assert_eq!(anchored(&folder)?, Some(moved.0));
    Ok(())
}

/// An automatic check leaves nothing unopened while the stored output is
/// another extractor's, also after a check that stopped once a batch was
/// published: that batch does not restore the producer.
#[test]
fn an_automatic_check_opens_every_file_under_another_producer() -> Result<()> {
    let names = (0..40)
        .map(|file| format!("note_{file:02}.txt"))
        .collect::<Vec<_>>();
    let files = names
        .iter()
        .map(|name| (name.clone(), format!("{name}\n").into_bytes()))
        .collect::<Vec<_>>();
    let folder = Folder::new("producer", &files)?;
    folder.check()?;
    let current = airk_core::EXTRACTOR_VERSION.as_bytes();
    assert_eq!(folder.producer()?, current);

    folder.set_producer(b"native-facts/0")?;
    folder.later(5 * MINUTE);
    folder.check()?;
    assert_eq!(
        folder.opened(),
        names,
        "nothing unchanged was left unopened"
    );
    assert_eq!(folder.producer()?, current, "a complete check restores it");

    // Forty saved files: the first batch of 32 is published during the scan.
    folder.set_producer(b"native-facts/0")?;
    folder.later(5 * MINUTE);
    for name in &names {
        folder.save(name, &format!("{name} saved\n"))?;
    }
    let before = folder.publication()?;
    let stopped = observing_steps(
        |step| match step {
            Step::Scanned => Err(anyhow::anyhow!("stopped after the scan")),
            _ => Ok(()),
        },
        || folder.check(),
    );
    assert!(stopped.is_err());
    assert_ne!(folder.publication()?, before, "a batch was published");
    assert_eq!(folder.producer()?, b"native-facts/0");

    folder.later(5 * MINUTE);
    folder.check()?;
    assert_eq!(folder.opened(), names);
    assert_eq!(folder.producer()?, current);
    Ok(())
}

/// What a check writes about its files is charged to the folder's quota
/// before it is written: both for a check that found nothing to publish and
/// for one that publishes. A refused write leaves the publication, its check
/// and the stored refusals as they were.
#[test]
fn what_a_check_writes_about_its_files_is_charged_first() -> Result<()> {
    // Long names, so that forty files' values outweigh the room left.
    let long = "a_name_long_enough_that_forty_stored_values_need_more_room".repeat(2);
    let mut files = (0..40)
        .map(|file| {
            let name = format!("{long}_{file:02}.txt");
            let text = format!("{file:02}\n").into_bytes();
            (name, text)
        })
        .collect::<Vec<_>>();
    files.push(("old.doc".into(), BINARY.to_vec()));
    let folder = Folder::new("quota", &files)?;
    folder.check()?;
    let stored = folder.stored()?;
    assert!(stored.refusals.contains_key("old.doc"), "{stored:?}");
    let state = || -> Result<_> {
        Ok((
            folder.publication()?,
            folder.reconciliation()?,
            folder.stored()?.refusals,
        ))
    };
    let before = state()?;

    // Room for 4 KiB more. The scan reserves half of it, and the record a
    // quarter: far below forty files' values.
    let quota = airk_store::quota::Quota::for_store(&folder.kernel.store)?;
    let status = quota.status()?;
    let taken = status
        .collections
        .get(&folder.collection)
        .map_or(0, |collection| {
            collection.used_bytes + collection.reserved_bytes
        });
    quota.configure(airk_store::quota::QuotaPolicy {
        collections: [(folder.collection.clone(), taken + 4096)].into(),
        ..Default::default()
    })?;
    let refused = |error: &anyhow::Error| {
        error
            .chain()
            .any(|cause| cause.is::<airk_store::quota::QuotaPressure>())
    };

    // Nothing changed. After a restart every file is opened, so the record
    // carries every file's values.
    folder.restart();
    folder.later(5 * MINUTE);
    let steps = Rc::new(RefCell::new(Vec::new()));
    let seen = steps.clone();
    let error = observing_steps(
        move |step| {
            seen.borrow_mut().push(step);
            Ok(())
        },
        || folder.check(),
    )
    .expect_err("the record does not fit");
    assert!(refused(&error), "{error:#}");
    assert!(
        steps.borrow().contains(&Step::Recording),
        "{:?}",
        steps.borrow()
    );
    assert_eq!(state()?, before);

    // One file changed: its publication carries the record too.
    folder.later(5 * MINUTE);
    folder.save(&files[39].0, "changed\n")?;
    let error = folder.check().expect_err("the publication does not fit");
    assert!(refused(&error), "{error:#}");
    assert_eq!(state()?, before);
    Ok(())
}

/// After a restart each recorded folder's automatic check waits for its own
/// startup delay, below two minutes, and then reads every file. A first index
/// and a refresh that someone asked for never wait.
#[test]
fn after_a_restart_each_folder_waits_for_its_own_startup_delay() -> Result<()> {
    let folders = [
        Folder::new("north", &Folder::text(&["a.txt"]))?,
        Folder::new("south", &Folder::text(&["a.txt"]))?,
    ];
    let delays = folders
        .each_ref()
        .map(|folder| Schedule::of(&folder.collection).startup_ms);
    assert!(delays.iter().all(|delay| *delay < STARTUP_MS));
    assert_ne!(delays[0], delays[1], "the folders start apart");
    for (folder, delay) in folders.iter().zip(delays) {
        let delay = i64::try_from(delay)? * MS;
        // The process has just started; a first index does not wait.
        folder.fake.borrow_mut().monotonic_ns = 0;
        folder.check()?;
        let before = (folder.publication()?, folder.reconciliation()?);

        folder.restart();
        folder.fake.borrow_mut().monotonic_ns = delay - MS;
        let error = folder.check().expect_err("it waits");
        let wait = error
            .downcast_ref::<StartupWait>()
            .context("a startup wait")?;
        assert_eq!(wait.ready_unix_ms, folder.wall_ms() + 1);
        assert_eq!(
            Kernel::service_enrichment_wait_reason(&error),
            Some(airk_core::service_resources::WaitReason::IndexCapacity)
        );
        assert!(folder.fake.borrow().reads.is_empty(), "nothing was read");
        assert_eq!((folder.publication()?, folder.reconciliation()?), before);

        // A refresh that someone asked for does not wait.
        folder.refresh()?;
        assert_eq!(folder.opened(), ["a.txt"]);

        folder.restart();
        folder.fake.borrow_mut().monotonic_ns = delay;
        folder.check()?;
        assert_eq!(folder.opened(), ["a.txt"], "after a restart, every file");
    }
    Ok(())
}

/// Both recorded folders see the same restart clock. The first can take its
/// automatic check while the other still has a pending delay.
#[test]
fn restarted_folders_use_separate_delays_on_the_same_process_clock() -> Result<()> {
    let one = Folder::new("north", &Folder::text(&["a.txt"]))?;
    let two = Folder::new("south", &Folder::text(&["a.txt"]))?;
    let earlier = Schedule::of(&one.collection).startup_ms;
    let later = Schedule::of(&two.collection).startup_ms;
    assert!(earlier != later && earlier < STARTUP_MS && later < STARTUP_MS);
    let (fast, slow, first_ms, second_ms) = if earlier < later {
        (&one, &two, earlier, later)
    } else {
        (&two, &one, later, earlier)
    };
    let wall_ns = fast.fake.borrow().wall_ns;
    for folder in [fast, slow] {
        folder.fake.borrow_mut().wall_ns = wall_ns;
        folder.check()?;
        folder.restart();
        folder.fake.borrow_mut().monotonic_ns = i64::try_from(first_ms)? * MS;
    }

    fast.check()?;
    assert_eq!(fast.opened(), ["a.txt"]);
    let before = slow
        .reconciliation()?
        .context("slow folder lost its prior scan")?;
    let error = slow.check().expect_err("the later folder is still pending");
    let wait = error
        .downcast_ref::<StartupWait>()
        .context("startup deferral")?;
    assert_eq!(wait.ready_unix_ms, slow.wall_ms() + second_ms - first_ms);
    assert!(slow.fake.borrow().reads.is_empty());
    assert_eq!(slow.reconciliation()?, Some(before));

    slow.later(i64::try_from(second_ms - first_ms)? * MS);
    slow.check()?;
    assert_eq!(slow.opened(), ["a.txt"]);
    Ok(())
}

/// Review Test 1: hold a file, restart the service, advance past the daily read,
/// and run several automatic passes. Only the held file and changed files are
/// opened after the first full pass (anchor and daily read are NOT held back).
#[test]
fn held_file_does_not_hold_back_clock_anchor_or_daily_read() -> Result<()> {
    let folder = Folder::new("held-anchor", &Folder::text(&["a.txt", "b.txt", "c.txt"]))?;
    // First pass indexes all 3 files.
    folder.check()?;
    assert_eq!(folder.opened(), ["a.txt", "b.txt", "c.txt"]);

    // Hold a.txt, restart the service, and run the first post-restart full pass.
    let _hold = airk_ingest::inject_in_use(&folder.root.join("a.txt"));
    folder.restart();
    folder.later(5 * MINUTE);
    folder.check()?;
    // First pass after restart opens every readable file (b.txt, c.txt) and
    // tries a.txt (which hits in-use before completing read).
    assert!(folder.opened().contains(&"b.txt".to_owned()));
    assert!(folder.opened().contains(&"c.txt".to_owned()));

    // Subsequent automatic pass: b.txt and c.txt MUST stay unopened!
    folder.later(5 * MINUTE);
    folder.check()?;
    assert!(
        !folder.opened().contains(&"b.txt".to_owned())
            && !folder.opened().contains(&"c.txt".to_owned()),
        "anchor must advance despite held a.txt; opened={:?}",
        folder.opened()
    );

    // Edit b.txt: only b.txt is opened (c.txt stays unopened!).
    folder.later(5 * MINUTE);
    folder.save("b.txt", "updated beta\n")?;
    folder.check()?;
    assert!(folder.opened().contains(&"b.txt".to_owned()));
    assert!(
        !folder.opened().contains(&"c.txt".to_owned()),
        "unchanged c.txt must stay unopened; opened={:?}",
        folder.opened()
    );

    // Advance into the next scheduled daily full read window (within GRACE_MS):
    // one full read runs and advances full_read_unix_ms, so the NEXT pass again
    // leaves b.txt and c.txt unopened!
    let schedule = Schedule::of("held-anchor");
    let next_slot = schedule
        .slot_before(folder.wall_ms())
        .context("current slot")?
        + DAY_MS;
    let delta_ms = next_slot + 60_000 - folder.wall_ms();
    folder.later(i64::try_from(delta_ms)? * MS);
    folder.check()?;
    assert!(
        folder.opened().contains(&"b.txt".to_owned()),
        "daily read must open b.txt; opened={:?}",
        folder.opened()
    );
    assert!(
        folder.opened().contains(&"c.txt".to_owned()),
        "daily read must open c.txt; opened={:?}",
        folder.opened()
    );

    folder.later(5 * MINUTE);
    folder.check()?;
    assert!(
        !folder.opened().contains(&"b.txt".to_owned())
            && !folder.opened().contains(&"c.txt".to_owned()),
        "daily read must advance despite held a.txt; opened={:?}",
        folder.opened()
    );
    Ok(())
}

/// Review Test 2: hold indexed files across an extractor version change.
/// Pass 1 marks only held files `older_extractor = true` while the folder
/// becomes `produced_here = true`. Pass 2 does NOT re-extract other files and
/// does NOT reuse a held file's old payload for a new copy. After release with
/// unchanged bytes, a held file with no sibling copy IS extracted fresh
/// (`report.indexed >= 1`, `older_extractor = false`).
#[test]
fn held_file_across_extractor_change_marks_only_that_file_and_reextracts_on_release() -> Result<()>
{
    let folder = Folder::new("held-upgrade", &Folder::text(&["a.txt", "b.txt", "c.txt"]))?;
    folder.check()?;
    assert!(folder.kernel.store.plain_read()?.produced_here()?);

    // Simulate an older extractor build by removing PRODUCER_KEY from SQLite.
    rusqlite::Connection::open(folder.kernel.store.directory().join("index.sqlite3"))?.execute(
        "DELETE FROM meta WHERE key=?1",
        [airk_store::current::file_checks::PRODUCER_KEY],
    )?;
    assert!(!folder.kernel.store.plain_read()?.produced_here()?);

    // Hold a.txt and c.txt during the upgrade pass.
    let hold_a = airk_ingest::inject_in_use(&folder.root.join("a.txt"));
    let hold_c = airk_ingest::inject_in_use(&folder.root.join("c.txt"));
    folder.later(5 * MINUTE);
    folder.check()?;
    assert!(
        folder.kernel.store.plain_read()?.produced_here()?,
        "folder must count as produced despite kept files"
    );
    let artifacts = folder.kernel.store.plain_read()?.artifacts()?;
    assert!(
        artifacts["a.txt"]
            .retained
            .as_ref()
            .is_some_and(|r| r.older_extractor),
        "held a.txt must carry older_extractor = true"
    );
    assert!(
        artifacts["c.txt"]
            .retained
            .as_ref()
            .is_some_and(|r| r.older_extractor),
        "held c.txt must carry older_extractor = true"
    );
    assert!(
        artifacts["b.txt"]
            .retained
            .as_ref()
            .is_some_and(|r| !r.older_extractor),
        "readable b.txt must be freshly extracted"
    );

    // Pass 2: b.txt stays unopened (not re-extracted!), and a new copy of
    // a.txt's bytes (`copy.txt`) MUST NOT reuse a.txt's older_extractor payload.
    let a_bytes = std::fs::read(folder.root.join("a.txt"))?;
    std::fs::write(folder.root.join("copy.txt"), &a_bytes)?;
    folder.later(5 * MINUTE);
    let report2 = folder.check()?;
    assert!(
        !folder.opened().contains(&"b.txt".to_owned()),
        "b.txt must not be re-opened or re-extracted on pass 2"
    );
    assert!(
        report2.indexed >= 1,
        "copy.txt must be freshly extracted rather than reusing older_extractor a.txt"
    );
    let artifacts2 = folder.kernel.store.plain_read()?.artifacts()?;
    assert!(
        artifacts2["copy.txt"]
            .retained
            .as_ref()
            .is_some_and(|r| !r.older_extractor),
        "copy.txt must be freshly extracted, never reusing older_extractor"
    );

    // Release c.txt (no sibling copy) and a.txt WITHOUT changing their bytes:
    // c.txt must be freshly extracted (indexed >= 1), and both clear older_extractor!
    drop(hold_c);
    drop(hold_a);
    folder.later(5 * MINUTE);
    let report3 = folder.check()?;
    assert!(
        report3.indexed >= 1,
        "released older_extractor c.txt must be freshly extracted even with identical bytes"
    );
    let artifacts3 = folder.kernel.store.plain_read()?.artifacts()?;
    assert!(
        artifacts3["a.txt"]
            .retained
            .as_ref()
            .is_some_and(|r| !r.older_extractor),
        "a.txt must clear older_extractor after release"
    );
    assert!(
        artifacts3["c.txt"]
            .retained
            .as_ref()
            .is_some_and(|r| !r.older_extractor),
        "c.txt must clear older_extractor after fresh extraction"
    );
    Ok(())
}

/// F7-RB-2: a refused known-binary file (`.sqlite`) that is held open across a
/// service restart stays left out (not reported as in use, stored refusal
/// preserved) on both the first post-restart full read and the following
/// automatic check, while the post-restart full read still opens every
/// readable file.
#[test]
fn held_refused_binary_survives_restart_and_subsequent_check() -> Result<()> {
    let mut files = Folder::text(&["a.txt"]);
    files.push(("cache.sqlite".into(), BINARY.to_vec()));
    let folder = Folder::new("held-refusal-restart", &files)?;

    // Pass 1: refuses `cache.sqlite` as Format and stores its refusal.
    let rep1 = folder.check()?;
    assert!(
        rep1.skipped
            .iter()
            .any(|s| s.path == "cache.sqlite" && s.code.as_deref() == Some("extraction_failed")),
        "pass 1 must refuse cache.sqlite as extraction_failed: {:?}",
        rep1.skipped
    );
    assert!(
        folder.stored()?.refusals.contains_key("cache.sqlite"),
        "pass 1 must store Format refusal for cache.sqlite"
    );

    // Hold `cache.sqlite`, restart the service (clearing process clock anchor),
    // and run the first check after restart (a full read with `skipping == false`).
    let _hold = airk_ingest::inject_in_use(&folder.root.join("cache.sqlite"));
    folder.restart();
    folder.later(5 * MINUTE);
    let rep2 = folder.check()?;
    assert!(
        folder.opened().contains(&"a.txt".to_owned()),
        "post-restart full read must still open readable a.txt; opened={:?}",
        folder.opened()
    );
    assert!(
        rep2.skipped
            .iter()
            .any(|s| s.path == "cache.sqlite" && s.code.as_deref() == Some("extraction_failed")),
        "post-restart full read must keep cache.sqlite as extraction_failed, not file_in_use: {:?}",
        rep2.skipped
    );
    assert!(
        !rep2
            .skipped
            .iter()
            .any(|s| s.code.as_deref() == Some("file_in_use")),
        "post-restart full read must report no file_in_use skip: {:?}",
        rep2.skipped
    );
    assert!(
        folder.stored()?.refusals.contains_key("cache.sqlite"),
        "post-restart full read must preserve stored refusal for cache.sqlite"
    );
    assert_eq!(
        folder
            .reconciliation()?
            .context("reconciliation after restart")?
            .in_use_files,
        0,
        "reconciliation must report 0 in-use files after restart"
    );

    // Check a second time (automatic check with `skipping == true`):
    // readable `a.txt` stays unopened, and `cache.sqlite` STILL stays left out!
    folder.later(5 * MINUTE);
    let rep3 = folder.check()?;
    assert!(
        !folder.opened().contains(&"a.txt".to_owned()),
        "second check must leave unchanged a.txt unopened; opened={:?}",
        folder.opened()
    );
    assert!(
        rep3.skipped
            .iter()
            .any(|s| s.path == "cache.sqlite" && s.code.as_deref() == Some("extraction_failed")),
        "second check must keep cache.sqlite as extraction_failed: {:?}",
        rep3.skipped
    );
    assert!(
        folder.stored()?.refusals.contains_key("cache.sqlite"),
        "second check must keep stored refusal for cache.sqlite"
    );
    assert_eq!(
        folder
            .reconciliation()?
            .context("reconciliation after second check")?
            .in_use_files,
        0,
        "reconciliation must report 0 in-use files on second check"
    );
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! The clock is injected and no test sleeps. The native backend registers real
//! directories but delivers nothing; each test delivers its own notices.
use super::*;
use anyhow::Context;
use std::{cell::Cell, rc::Rc};

const TURN: Duration = Duration::from_millis(250);
const JOB: Sha256Digest = Sha256Digest::from_bytes([0x11; 32]);
const NEXT_JOB: Sha256Digest = Sha256Digest::from_bytes([0x22; 32]);

struct Bench {
    _owner: tempfile::TempDir,
    base: PathBuf,
    root: PathBuf,
    project: ProjectBinding,
    clock: Rc<Cell<Instant>>,
    watcher: SourceWatcher,
    /// Every scan the watcher asked for, in order.
    requests: Vec<ProjectBinding>,
}

impl Bench {
    fn new() -> Result<Self> {
        Self::with_proof(true)
    }
    fn with_proof(proves_continuity: bool) -> Result<Self> {
        let owner = tempfile::tempdir()?;
        let base = owner.path().canonicalize()?;
        let clock = Rc::new(Cell::new(Instant::now()));
        let read = clock.clone();
        let mut watcher = SourceWatcher::with_clock(Box::new(move || read.get()));
        watcher.watcher = DirectoryWatcher::new(|_| {}, notify::Config::default()).ok();
        ensure!(watcher.watcher.is_some(), "native backend unavailable");
        // Injected, so that the decisions are the same on every platform.
        watcher.proves_continuity = proves_continuity;
        let mut bench = Self {
            _owner: owner,
            root: base.join("source"),
            base,
            project: Sha256Digest::from_bytes([0; 32]),
            clock,
            watcher,
            requests: vec![],
        };
        bench.project = bench.add("source")?;
        Ok(bench)
    }
    /// Install one more folder with one nested directory and one saved file.
    fn add(&mut self, name: &str) -> Result<ProjectBinding> {
        self.add_at(name, self.base.join(name))
    }
    fn add_at(&mut self, name: &str, root: PathBuf) -> Result<ProjectBinding> {
        fs::create_dir_all(root.join("nested"))?;
        fs::write(root.join("nested/saved.txt"), b"saved")?;
        let registration = ProjectRegistration::new(
            root.to_str().unwrap().into(),
            self.base.join("data").to_str().unwrap().into(),
            name.into(),
        )?;
        let project = registration.binding;
        self.watcher.install(Binding {
            source_policy: None,
            registration,
            epoch: 1,
            configuration_observed: true,
            additional_roots: vec![],
            remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
        })?;
        Ok(project)
    }
    fn advance(&self, by: Duration) {
        self.clock.set(self.clock.get() + by);
    }
    fn of(&self, project: ProjectBinding) -> WatchContinuity {
        self.watcher.entries[&project].continuity()
    }
    fn state(&self) -> WatchContinuity {
        self.of(self.project)
    }
    /// One watcher turn whose requests are recorded and acknowledged at once.
    fn turn(&mut self) -> Result<WatchContinuity> {
        self.advance(TURN);
        self.watcher.poll()?;
        for notice in self.watcher.notices(32)? {
            self.requests.push(notice.project);
            self.watcher
                .acknowledge(notice.project, notice.epoch, notice.sequence);
        }
        Ok(self.state())
    }
    /// Turns until every folder has an unbroken watch and nothing is pending.
    fn settle(&mut self) -> Result<u64> {
        for _ in 0..400 {
            let state = self.turn()?;
            if self.watcher.entries.values().all(|entry| {
                let state = entry.continuity();
                state.gap_epoch.is_some() && !state.pending
            }) {
                return Ok(state.gap_epoch.unwrap());
            }
        }
        anyhow::bail!("the watcher never began an unbroken watch")
    }
    /// Count registration attempts from now on. None is refused.
    fn count_registrations(&mut self) -> Rc<Cell<usize>> {
        let attempts = Rc::new(Cell::new(0));
        let counted = attempts.clone();
        self.watcher.refuse = Some(Box::new(move |_| {
            counted.set(counted.get() + 1);
            false
        }));
        attempts
    }
    /// What the native callback forwards for a created, removed or renamed path.
    fn move_notice(&self, path: &Path) -> Result<()> {
        self.watcher.topology.store(true, Ordering::Release);
        self.watcher.moves.try_send(path.into())?;
        self.notice(path)
    }
    fn notice(&self, path: &Path) -> Result<()> {
        Ok(self.watcher.sender.try_send(vec![path.into()])?)
    }
    /// Put another directory at the root's path, which nothing reports.
    fn replace_root(&self) -> Result<()> {
        fs::rename(&self.root, self.root.with_extension("old"))?;
        Ok(fs::create_dir(&self.root)?)
    }
}

#[test]
fn a_new_watcher_vouches_for_nothing_until_a_walk_finds_every_directory_watched() -> Result<()> {
    let mut bench = Bench::new()?;
    assert_eq!(
        bench.state(),
        WatchContinuity {
            gap_epoch: None,
            changes: 0,
            pending: false,
            roots: None,
            closed: None,
        }
    );
    // The first walk registers two directories. Only the second can find that
    // nothing appeared in between.
    assert_eq!(bench.settle()?, 1);
    assert_eq!(bench.watcher.watched.len(), 2);
    let expected = roots_digest([&RootIdentity::of(&bench.root)?]);
    assert_eq!(bench.state().roots, Some(expected));
    let update = bench.watcher.continuity_updates(8);
    assert_eq!(update.len(), 1);
    assert_eq!(update[0].continuity, bench.state());
    assert_eq!(update[0].epoch, 1);
    assert!(bench.watcher.continuity_updates(8).is_empty());
    Ok(())
}

#[test]
fn a_change_is_numbered_when_taken_up_and_pending_until_recorded() -> Result<()> {
    let mut bench = Bench::new()?;
    let epoch = bench.settle()?;
    let before = bench.state();
    bench.notice(&bench.root.join("nested/saved.txt"))?;
    // Still in the queue: the watcher has not seen it and cannot say so.
    assert_eq!(bench.state(), before);
    let state = bench.turn()?;
    assert_eq!(state.changes, before.changes + 1);
    assert!(state.pending);
    assert_eq!(bench.settle()?, epoch);
    assert_eq!(bench.state().changes, before.changes + 1);
    // A directory's own timestamp is no file change, so it keeps the number.
    bench.notice(&bench.root.join("nested"))?;
    let state = bench.turn()?;
    assert_eq!(state.changes, before.changes + 1);
    assert!(state.pending);
    Ok(())
}

#[test]
fn a_job_is_closed_only_after_every_earlier_notice_has_been_taken_up() -> Result<()> {
    let mut bench = Bench::new()?;
    bench.settle()?;
    let file = bench.root.join("nested/saved.txt");
    let before = bench.state().changes;
    // One poll takes up sixteen notices. The eighteenth is taken up by the next.
    for _ in 0..18 {
        bench.notice(&file)?;
    }
    bench.watcher.close(bench.project, JOB);
    let state = bench.turn()?;
    assert_eq!(state.closed, None, "a batch was left in the queue");
    assert_eq!(state.changes, before + 16);
    let state = bench.turn()?;
    assert_eq!(state.closed, Some(JOB));
    assert_eq!(state.changes, before + 18);

    // A callback that is delivered late is numbered after the report. The job
    // stays closed and the higher number tells the reader about the change.
    bench.notice(&file)?;
    let state = bench.turn()?;
    assert_eq!((state.closed, state.changes), (Some(JOB), before + 19));

    // Lost notices cannot be taken up, so nothing is closed in that turn.
    bench.watcher.close(bench.project, NEXT_JOB);
    bench.watcher.overflow.store(true, Ordering::Release);
    let state = bench.turn()?;
    assert_eq!(state.gap_epoch, None);
    // A folder that is not installed is ignored.
    bench.watcher.close(Sha256Digest::from_bytes([9; 32]), JOB);
    Ok(())
}

/// The job was closed long ago. Then more notices arrive than one turn takes
/// up, and the one for this folder is behind those of another.
#[test]
fn notices_left_in_the_queue_are_reported_until_a_turn_empties_it() -> Result<()> {
    let mut bench = Bench::new()?;
    let other = bench.add("other")?;
    bench.settle()?;
    bench.watcher.close(bench.project, JOB);
    let closed = bench.turn()?;
    assert_eq!(closed.closed, Some(JOB));
    let emptied = bench.clock.get();
    bench.advance(TURN);
    assert_eq!(bench.watcher.emptied(), Some(emptied));

    let before = bench.of(other).changes;
    for _ in 0..16 {
        bench.notice(&bench.base.join("other/nested/saved.txt"))?;
    }
    bench.notice(&bench.root.join("nested/saved.txt"))?;
    let state = bench.turn()?;
    assert_eq!(state.changes, closed.changes, "its notice still waits");
    assert_eq!(bench.of(other).changes, before + 16);
    assert_eq!(bench.watcher.emptied(), None);
    let state = bench.turn()?;
    assert_eq!(state.changes, before + 17);
    assert_eq!(bench.watcher.emptied(), Some(bench.clock.get()));
    Ok(())
}

#[test]
fn overflow_ends_the_epoch_and_a_healthy_backend_begins_another() -> Result<()> {
    let mut bench = Bench::new()?;
    let epoch = bench.settle()?;
    bench.watcher.observations(32);
    bench.watcher.overflow.store(true, Ordering::Release);
    let state = bench.turn()?;
    assert_eq!((state.gap_epoch, state.roots), (None, None));
    assert!(state.pending);
    let mut backends = Vec::new();
    let renewed = loop {
        for observation in bench.watcher.observations(32) {
            backends.push((observation.backend, observation.failure));
        }
        ensure!(backends.len() < 400, "watching never resumed");
        if let Some(renewed) = bench.turn()?.gap_epoch {
            break renewed;
        }
    };
    assert_eq!(
        backends.first(),
        Some(&(
            WatchBackend::PeriodicFallback,
            Some(WatchFailure::EventOverflow)
        ))
    );
    assert_eq!(renewed, epoch + 1);
    assert!(bench.state().pending, "the new watch needs its own scan");
    Ok(())
}

#[test]
fn a_new_directory_is_pending_until_walked_and_only_a_watched_one_is_a_gap() -> Result<()> {
    let mut bench = Bench::new()?;
    fs::write(bench.root.join(".gitignore"), b"skipped/\n")?;
    let epoch = bench.settle()?;
    let skipped = bench.root.join("skipped");
    fs::create_dir(&skipped)?;
    bench.move_notice(&skipped)?;
    assert!(bench.turn()?.pending);
    assert_eq!(bench.settle()?, epoch);

    let added = bench.root.join("added");
    fs::create_dir(&added)?;
    bench.move_notice(&added)?;
    assert!(bench.turn()?.pending);
    assert_eq!(bench.settle()?, epoch + 1);
    assert!(bench.watcher.watched.contains(&added));
    assert!(!bench.watcher.watched.contains(&skipped));
    Ok(())
}

#[test]
fn a_directory_replaced_at_the_same_path_is_watched_again() -> Result<()> {
    let mut bench = Bench::new()?;
    let epoch = bench.settle()?;
    let nested = bench.root.join("nested");
    fs::remove_dir_all(&nested)?;
    fs::create_dir(&nested)?;
    bench.move_notice(&nested)?;
    // The dead registration is dropped in this turn, and no walk ends in it
    // that started earlier.
    bench.advance(TURN);
    bench.watcher.take_moves(bench.clock.get());
    assert_eq!(bench.state().gap_epoch, None);
    assert!(!bench.watcher.watched.contains(&nested));
    assert_eq!(bench.settle()?, epoch + 1);
    assert!(bench.watcher.watched.contains(&nested));
    Ok(())
}

#[test]
fn a_replaced_root_ends_the_epoch_without_any_event_and_only_for_its_folder() -> Result<()> {
    let mut bench = Bench::new()?;
    let other = bench.add("other")?;
    bench.settle()?;
    let (before, kept) = (bench.state(), bench.of(other));
    bench.replace_root()?;
    bench.watcher.verify_roots(bench.clock.get());
    assert_eq!(bench.state().gap_epoch, None);
    assert_eq!(bench.state().roots, None);
    assert_eq!(bench.of(other), kept);
    bench.settle()?;
    let after = bench.state();
    assert!(after.gap_epoch > before.gap_epoch);
    assert_ne!(after.roots, before.roots);
    assert_eq!(bench.of(other), kept);
    Ok(())
}

#[test]
fn an_unreadable_root_has_no_epoch() -> Result<()> {
    let mut bench = Bench::new()?;
    bench.settle()?;
    fs::rename(&bench.root, bench.root.with_extension("old"))?;
    for _ in 0..80 {
        assert_eq!(bench.turn()?.gap_epoch, None);
    }
    assert_eq!(bench.state().roots, None);
    Ok(())
}

#[test]
fn a_reinstalled_folder_never_reuses_a_number() -> Result<()> {
    let mut bench = Bench::new()?;
    let epoch = bench.settle()?;
    bench.notice(&bench.root.join("nested/saved.txt"))?;
    bench.settle()?;
    let changes = bench.state().changes;
    bench.add("source")?;
    assert_eq!(bench.state().gap_epoch, None);
    assert!(bench.settle()? > epoch);
    bench.notice(&bench.root.join("nested/saved.txt"))?;
    assert!(bench.turn()?.changes > changes);
    Ok(())
}

#[test]
fn a_platform_that_cannot_confirm_its_stream_still_prompts_scans_but_never_vouches() -> Result<()> {
    let mut bench = Bench::with_proof(false)?;
    for _ in 0..80 {
        assert_eq!(bench.turn()?.gap_epoch, None);
    }
    assert_eq!(bench.requests, [bench.project]);
    bench.notice(&bench.root.join("nested/saved.txt"))?;
    let state = bench.turn()?;
    assert!(state.pending);
    assert_eq!((state.gap_epoch, state.changes), (None, 1));
    for _ in 0..12 {
        bench.turn()?;
    }
    assert_eq!(bench.requests, [bench.project, bench.project]);
    Ok(())
}

/// Startup, a topology change, a replaced root, a notice and a long quiet time
/// with two folders. Each event costs one scan of the folder it concerns.
#[test]
fn two_folders_ask_only_for_the_scans_that_concern_them() -> Result<()> {
    let mut bench = Bench::new()?;
    let other = bench.add("other")?;
    let first = bench.project;
    bench.settle()?;
    let mut started = std::mem::take(&mut bench.requests);
    started.sort();
    let mut both = vec![first, other];
    both.sort();
    assert_eq!(started, both, "startup asks once for each folder");

    // Directories come and go in the first folder only.
    for name in ["one", "two"] {
        let added = bench.root.join(name);
        fs::create_dir(&added)?;
        bench.move_notice(&added)?;
    }
    bench.settle()?;
    assert!(!bench.requests.is_empty());
    assert!(bench.requests.len() <= 2, "{:?}", bench.requests);
    assert!(
        std::mem::take(&mut bench.requests)
            .iter()
            .all(|project| *project == first)
    );

    bench.replace_root()?;
    bench.settle()?;
    for _ in 0..12 {
        bench.turn()?;
    }
    bench.settle()?;
    assert!(!bench.requests.is_empty());
    assert!(
        std::mem::take(&mut bench.requests)
            .iter()
            .all(|project| *project == first)
    );

    // The supervisor alone asks for the periodic scan, so an hour without
    // notices brings none from here.
    for _ in 0..360 {
        bench.advance(Duration::from_secs(10));
        bench.turn()?;
    }
    assert!(bench.requests.is_empty(), "{:?}", bench.requests);
    Ok(())
}

/// Both forms of removal, with a registration below the one that is named. The
/// old path's notice comes first and the new path's notice separately.
#[test]
fn a_moved_or_removed_directory_takes_the_registrations_below_it_along() -> Result<()> {
    for renamed in [true, false] {
        let mut bench = Bench::new()?;
        let nested = bench.root.join("nested");
        fs::create_dir(nested.join("deep"))?;
        let other = bench.add("other")?;
        bench.settle()?;
        let epoch = bench.state().gap_epoch.unwrap();
        let kept = bench.of(other);
        assert!(bench.watcher.watched.contains(&nested.join("deep")));
        let moved = bench.root.join("moved");
        if renamed {
            fs::rename(&nested, &moved)?;
            bench.move_notice(&nested)?;
            bench.move_notice(&moved)?;
        } else {
            fs::remove_dir_all(&nested)?;
            bench.move_notice(&nested)?;
        }
        bench.watcher.take_moves(bench.clock.get());
        assert_eq!(bench.state().gap_epoch, None);
        let left = bench.watcher.watched.iter().cloned().collect::<Vec<_>>();
        assert_eq!(
            left,
            [
                bench.base.join("other"),
                bench.base.join("other/nested"),
                bench.root.clone()
            ]
        );
        bench.settle()?;
        assert!(bench.state().gap_epoch.unwrap() > epoch);
        assert_eq!(bench.watcher.watched.contains(&moved.join("deep")), renamed);
        assert!(!bench.watcher.watched.contains(&nested));
        assert_eq!(bench.of(other), kept, "the other folder is untouched");
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn an_ignored_ancestor_moved_out_and_back_withdraws_the_inner_projects_current_scan() -> Result<()>
{
    let mut bench = Bench::new()?;
    let leading = bench.root.join("ignored");
    let inner = leading.join("proj_b");
    let project = bench.add_at("proj-b", inner.clone())?;
    fs::write(bench.root.join(".gitignore"), b"ignored/\n")?;
    // Take real Windows notices through the source watcher's callback.
    bench.watcher.connect();
    bench.settle()?;
    assert!(bench.watcher.watched.contains(&bench.root));
    assert!(!bench.watcher.watched.contains(&leading));
    assert!(bench.watcher.watched.contains(&inner));

    let until = Instant::now() + Duration::from_secs(30);
    bench.watcher.close(project, JOB);
    while bench.of(project).closed != Some(JOB) {
        ensure!(Instant::now() < until, "the inner scan did not close");
        bench.turn()?;
    }
    let earlier_epoch = bench.of(project).gap_epoch;
    let identity = RootIdentity::of(&inner)?;

    let outside = bench.base.join("moved");
    fs::rename(&leading, &outside)?;
    fs::write(
        outside.join("proj_b/nested/saved.txt"),
        b"edited outside the watched tree",
    )?;
    fs::rename(&outside, &leading)?;
    assert!(RootIdentity::of(&inner)?.same(&identity));

    // Settle the native queue without giving the source watcher a turn while
    // the inner root is away. The move notices must revoke the old proof.
    let adapter = bench.watcher.watcher.as_mut().context("native watcher")?;
    while !watcher::caught_up(adapter, CATCH_UP)? {
        ensure!(
            Instant::now() < until,
            "the native move notices did not settle"
        );
    }
    bench.turn()?;
    assert_ne!(bench.of(project).gap_epoch, earlier_epoch);
    assert_eq!(bench.of(project).closed, None);
    Ok(())
}

#[test]
fn only_a_generated_short_name_is_ambiguous() {
    for (name, short) in [
        ("LONGNA~1", true),
        ("LONGNA~1.TXT", true),
        ("AB~12.C", true),
        ("notes.txt~", false),
        ("~WRD0001.tmp", false),
        ("~1", false),
        ("a~b", false),
        ("long name~1.txt", false),
        ("LONGNA~1.html", false),
        ("nested", false),
    ] {
        assert_eq!(short_name(Path::new(name)), short, "{name}");
    }
}

/// The registrations being renewed may report their loss again while they
/// retire. The renewal under way already answers that.
#[test]
fn one_renewal_answers_the_loss_that_caused_it() -> Result<()> {
    let mut bench = Bench::new()?;
    let epoch = bench.settle()?;
    let attempts = bench.count_registrations();
    bench.watcher.overflow.store(true, Ordering::Release);
    for _ in 0..80 {
        bench.turn()?;
        if bench.watcher.watched.is_empty() {
            break;
        }
    }
    assert!(bench.watcher.force_rebind);
    assert_eq!(attempts.get(), 0);

    bench.watcher.overflow.store(true, Ordering::Release);
    let plan = bench.watcher.plan.take().context("no renewal under way")?;
    assert!(plan.publishing);
    bench.watcher.plan = bench.watcher.publish_plan(plan)?;
    assert!(!bench.watcher.force_rebind);
    assert!(!bench.watcher.overflow.load(Ordering::Acquire));
    assert!(bench.state().pending, "the loss still needs a scan");
    assert_eq!(attempts.get(), 2);

    assert_eq!(bench.settle()?, epoch + 1);
    for _ in 0..80 {
        bench.turn()?;
    }
    assert_eq!(bench.state().gap_epoch, Some(epoch + 1));
    assert_eq!(attempts.get(), 2, "each directory was registered once");
    Ok(())
}

/// Every registration of the first folder is refused. It asks for one scan, is
/// never vouched for, and is tried again at the periodic pace.
#[test]
fn a_folder_whose_registrations_all_fail_settles_and_leaves_the_other_alone() -> Result<()> {
    let mut bench = Bench::new()?;
    let refused = bench.root.clone();
    for number in 0..199 {
        fs::create_dir(refused.join(format!("directory_{number:03}")))?;
    }
    let healthy = bench.add("other")?;
    let attempts = Rc::new(Cell::new(0));
    let counted = attempts.clone();
    let (below, refusing) = (refused.clone(), Rc::new(Cell::new(true)));
    let refuses = refusing.clone();
    bench.watcher.refuse = Some(Box::new(move |path| {
        let refuse = refuses.get() && path.starts_with(&below);
        counted.set(counted.get() + usize::from(refuse));
        refuse
    }));

    let started = bench.clock.get();
    while bench.of(healthy).gap_epoch.is_none() {
        assert_eq!(bench.turn()?.gap_epoch, None);
        ensure!(
            bench.clock.get() - started < Duration::from_secs(60),
            "the refused folder held up the healthy one"
        );
    }
    let epoch = bench.of(healthy).gap_epoch;
    // 201 directories, yet no walk tries more than 64 of them.
    for _ in 0..400 {
        bench.turn()?;
    }
    assert_eq!(bench.state().gap_epoch, None);
    assert_eq!(bench.of(healthy).gap_epoch, epoch);
    assert_eq!(
        bench.requests.iter().filter(|id| **id != healthy).count(),
        1,
        "a refusal is no reason for another scan"
    );
    let observed = bench.watcher.observations(32);
    let mine = observed
        .iter()
        .find(|observation| observation.project == bench.project)
        .unwrap();
    assert_eq!(mine.failure, Some(WatchFailure::BackendUnavailable));
    assert_eq!(mine.native_roots, 0);
    // A hundred seconds hold at most ten periodic walks.
    let before = attempts.get();
    for _ in 0..400 {
        bench.turn()?;
    }
    let walked = attempts.get() - before;
    assert!((64..=11 * 64).contains(&walked), "{walked} attempts");

    // Every directory gets its turn, so the folder recovers without a restart.
    refusing.set(false);
    bench.settle()?;
    assert!(bench.state().gap_epoch.is_some());
    assert_eq!(bench.of(healthy).gap_epoch, epoch);
    Ok(())
}

#[test]
fn one_refused_directory_leaves_its_whole_folder_unproven_until_it_is_registered() -> Result<()> {
    let mut bench = Bench::new()?;
    let epoch = bench.settle()?;
    let refusing = Rc::new(Cell::new(true));
    let (added, refuses) = (bench.root.join("added"), refusing.clone());
    let path = added.clone();
    bench.watcher.refuse = Some(Box::new(move |found| refuses.get() && found == path));
    fs::create_dir(&added)?;
    bench.move_notice(&added)?;
    for _ in 0..80 {
        bench.turn()?;
    }
    assert_eq!(bench.state().gap_epoch, None);
    assert_eq!(bench.state().roots, None);
    assert_eq!(bench.watcher.watched.len(), 2, "the others stay registered");
    refusing.set(false);
    assert_eq!(bench.settle()?, epoch + 1);
    Ok(())
}

/// The watch is attached to the first directory, and nothing reports that another
/// one has taken its path. The walk reads the second one's identity.
#[cfg(windows)]
#[test]
fn a_root_whose_watch_has_another_directory_open_is_registered_again() -> Result<()> {
    let mut bench = Bench::new()?;
    // Both directories exist at once, so they cannot share a file ID.
    let root = bench.root.clone();
    assert!(bench.watcher.register(&root));
    bench.replace_root()?;
    fs::create_dir(root.join("nested"))?;
    let attempts = bench.count_registrations();
    assert_eq!(bench.state().gap_epoch, None);

    // The turn that finds the other directory reports the root as uncovered,
    // and drops the registration that watches the wrong one.
    let mut observed = None;
    for _ in 0..400 {
        bench.turn()?;
        observed = bench.watcher.observations(16).pop();
        if observed.is_some() {
            break;
        }
    }
    let observed = observed.context("no turn published a plan")?;
    assert_eq!(observed.native_roots, 0);
    assert_eq!(observed.backend, WatchBackend::PeriodicFallback);
    assert_eq!(observed.failure, Some(WatchFailure::BackendUnavailable));
    assert!(!bench.watcher.watched.contains(&root));
    assert_eq!(bench.state().gap_epoch, None);

    assert_eq!(bench.settle()?, 1);
    // The nested directory, then both of them once the difference was seen.
    assert_eq!(attempts.get(), 3);
    let now = RootIdentity::of(&root)?;
    let adapter = bench.watcher.watcher.as_ref().context("no adapter")?;
    assert_eq!(
        watcher::attached(adapter, &root, &now)?,
        Attachment::Attached
    );
    assert_eq!(bench.state().roots, Some(roots_digest([&now])));
    Ok(())
}

/// Windows cannot say which folder the root's watch has open, but the watch
/// works. It stays, and counts as native coverage, but no unbroken watch begins.
#[cfg(windows)]
#[test]
fn a_watch_whose_folder_cannot_be_identified_stays_and_proves_nothing() -> Result<()> {
    let mut bench = Bench::new()?;
    // An adapter that delivers what Windows reports.
    bench.watcher.watcher = None;
    bench.watcher.connect();
    let adapter = bench.watcher.watcher.as_ref().context("no adapter")?;
    adapter.hide_identity(&bench.root);
    let mut observed = None;
    for _ in 0..400 {
        bench.turn()?;
        if let Some(found) = bench.watcher.observations(16).pop() {
            observed = Some(found);
        }
        if observed.is_some() && bench.watcher.plan.is_none() {
            break;
        }
    }
    let observed = observed.context("no turn published a plan")?;
    assert_eq!(observed.native_roots, 1);
    assert_eq!(observed.backend, WatchBackend::Native);
    assert_eq!(observed.failure, None);
    assert!(bench.watcher.watched.contains(&bench.root));
    assert_eq!(bench.state().gap_epoch, None);

    // A real change still arrives through that watch and asks for a scan.
    let asked = bench.requests.len();
    fs::write(bench.root.join("changed.txt"), b"changed")?;
    let give_up = Instant::now() + Duration::from_secs(60);
    while bench.requests.len() == asked {
        ensure!(Instant::now() < give_up, "the change did not arrive");
        bench.turn()?;
    }
    assert!(bench.watcher.watched.contains(&bench.root));
    assert_eq!(bench.state().gap_epoch, None);
    Ok(())
}

/// A root configured in another case than its directory's own is admitted, and
/// registered, identified and given up under the directory's spelling.
#[cfg(windows)]
#[test]
fn a_root_spelled_in_another_case_is_registered_under_its_own() -> Result<()> {
    let mut bench = Bench::new()?;
    let actual = bench.base.join("Spelled");
    fs::create_dir_all(actual.join("nested"))?;
    let configured = bench.base.join("SPELLED");
    let registration = ProjectRegistration::new(
        configured.to_str().unwrap().into(),
        bench.base.join("data").to_str().unwrap().into(),
        "spelled".into(),
    )?;
    let project = registration.binding;
    bench.watcher.install(Binding {
        source_policy: None,
        registration,
        epoch: 1,
        configuration_observed: true,
        additional_roots: vec![],
        remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
    })?;
    bench.settle()?;
    assert!(bench.watcher.watched.contains(&actual));
    assert!(bench.watcher.watched.contains(&actual.join("nested")));
    assert!(!bench.watcher.watched.contains(&configured));
    let known = RootIdentity::of(&configured)?;
    assert_eq!(
        bench.watcher.entries[&project].continuity().roots,
        Some(roots_digest([&known]))
    );
    let adapter = bench.watcher.watcher.as_ref().context("no adapter")?;
    assert_eq!(
        watcher::attached(adapter, &actual, &known)?,
        Attachment::Attached
    );

    bench.watcher.remove(project);
    for _ in 0..400 {
        if !bench.watcher.watched.contains(&actual) {
            break;
        }
        bench.turn()?;
    }
    assert!(!bench.watcher.watched.contains(&actual));
    let adapter = bench.watcher.watcher.as_ref().context("no adapter")?;
    assert_eq!(
        watcher::attached(adapter, &actual, &known)?,
        Attachment::Detached
    );
    Ok(())
}

/// In a case-sensitive folder, a junction can be named like its target but for
/// case. A root reached through one is refused, although a case-blind
/// comparison of its spelling finds nothing wrong.
#[cfg(windows)]
#[test]
fn a_root_reached_through_a_link_that_differs_only_in_case_is_refused() -> Result<()> {
    let mut bench = Bench::new()?;
    let cased = bench.base.join("cased");
    fs::create_dir(&cased)?;
    let made = std::process::Command::new("fsutil")
        .args(["file", "setCaseSensitiveInfo"])
        .arg(&cased)
        .arg("enable")
        .stdout(std::process::Stdio::null())
        .status()?;
    if !made.success() {
        eprintln!("SKIPPED: Windows refused to make the folder case-sensitive");
        return Ok(());
    }
    fs::create_dir_all(cased.join("admitted/leaf/nested"))?;
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(cased.join("Admitted"))
        .arg(cased.join("admitted"))
        .stdout(std::process::Stdio::null())
        .status()?;
    ensure!(made.success(), "junction creation failed");
    let configured = cased.join("Admitted").join("leaf");
    let registration = ProjectRegistration::new(
        configured.to_str().unwrap().into(),
        bench.base.join("data").to_str().unwrap().into(),
        "linked".into(),
    )?;
    let project = registration.binding;
    bench.watcher.install(Binding {
        source_policy: None,
        registration,
        epoch: 1,
        configuration_observed: true,
        additional_roots: vec![],
        remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
    })?;
    let mut observed = None;
    for _ in 0..400 {
        bench.turn()?;
        let found = bench.watcher.observations(16);
        if let Some(found) = found.into_iter().find(|found| found.project == project) {
            observed = Some(found);
            break;
        }
    }
    let observed = observed.context("no turn published a plan")?;
    assert_eq!(observed.native_roots, 0);
    assert_eq!(observed.failure, Some(WatchFailure::RootUnavailable));
    let leaf = comparison_path(&cased.join("admitted/leaf"));
    assert!(
        bench
            .watcher
            .watched
            .iter()
            .all(|watched| !comparison_path(watched).starts_with(&leaf)),
        "nothing below the link is watched"
    );
    assert_eq!(bench.watcher.entries[&project].continuity().gap_epoch, None);
    Ok(())
}

/// The queue is empty, but the adapter may still have a notice for it.
#[cfg(windows)]
#[test]
fn an_empty_queue_proves_nothing_while_the_adapter_is_held_up() -> Result<()> {
    let mut bench = Bench::new()?;
    let (entered, entry) = mpsc::channel();
    let (release, gate) = mpsc::channel::<()>();
    let handler = move |_: notify::Result<notify::Event>| {
        let _ = entered.send(());
        let _ = gate.recv();
    };
    let mut held = DirectoryWatcher::new(handler, notify::Config::default())?;
    held.watch(&bench.root, RecursiveMode::NonRecursive)?;
    fs::write(bench.root.join("new.txt"), b"new")?;
    entry.recv_timeout(Duration::from_secs(60))?;
    bench.watcher.watcher = Some(held);
    // No plan is due, because registering would wait for the held thread.
    bench.watcher.plan = None;
    bench.watcher.refresh = bench.clock.get();
    bench.watcher.close(bench.project, JOB);
    for _ in 0..2 {
        assert_eq!(bench.turn()?.closed, None);
        assert_eq!(bench.watcher.emptied(), None);
    }
    drop(release);
    let give_up = Instant::now() + Duration::from_secs(60);
    while bench.watcher.emptied().is_none() {
        ensure!(Instant::now() < give_up, "the adapter did not catch up");
        bench.watcher.refresh = bench.clock.get();
        bench.turn()?;
    }
    assert_eq!(bench.state().closed, Some(JOB));
    Ok(())
}

/// Removing one folder replaces the adapter for all of them, whatever an earlier
/// adapter left behind. The fourth one after three such ends is refused, and the
/// remaining folder says so instead of counting on it.
#[cfg(windows)]
#[test]
fn a_policy_fence_gets_no_adapter_beyond_the_abandoned_limit() -> Result<()> {
    use std::sync::atomic::AtomicUsize;
    static ABANDONED: AtomicUsize = AtomicUsize::new(0);
    let mut bench = Bench::new()?;
    bench.watcher.abandoned = Some(&ABANDONED);
    for abandoned in 1..=3 {
        let other = bench.add("other")?;
        bench.settle()?;
        assert!(bench.watcher.watcher.is_some());
        bench.watcher.observations(16);
        // As if reads of the adapter that this fence drops never ended.
        ABANDONED.store(abandoned, Ordering::Release);
        bench.watcher.fence_policy(other);
        assert!(bench.watcher.watcher.is_none());
        assert_eq!(bench.state().gap_epoch, None);
    }
    for _ in 0..100 {
        bench.turn()?;
        assert!(bench.watcher.watcher.is_none());
        assert_eq!(bench.state().gap_epoch, None);
    }
    let observed = bench.watcher.observations(16);
    let [observed] = observed.as_slice() else {
        anyhow::bail!("one folder is left");
    };
    assert_eq!(observed.native_roots, 0);
    assert_eq!(observed.backend, WatchBackend::PeriodicFallback);
    assert_eq!(observed.failure, Some(WatchFailure::BackendUnavailable));
    assert_eq!(bench.watcher.counts(), (0, 1));
    Ok(())
}

/// Fencing one folder ends the adapter that every folder shares, and ending it
/// can take seconds. The other folder, whose unbroken watch was already
/// reported, is reported as no longer watched before that, and the fence does
/// not wait for the adapter at all.
#[cfg(windows)]
#[test]
fn a_slow_adapter_end_comes_after_every_folder_is_reported_unwatched() -> Result<()> {
    let mut bench = Bench::new()?;
    let fenced = bench.add("fenced")?;
    let epoch = bench.settle()?;
    let reported = bench.watcher.continuity_updates(8);
    assert!(
        reported
            .iter()
            .any(|update| update.project == bench.project
                && update.continuity.gap_epoch == Some(epoch)),
        "the other folder's watch was reported"
    );

    // An adapter whose thread is held in its callback cannot end until it is
    // let go, as when Windows is slow to finish the reads it cancels.
    let (entered, entry) = mpsc::channel();
    let (release, gate) = mpsc::channel::<()>();
    let handler = move |_: notify::Result<notify::Event>| {
        let _ = entered.send(());
        let _ = gate.recv();
    };
    let mut held = DirectoryWatcher::new(handler, notify::Config::default())?;
    held.watch(&bench.root, RecursiveMode::NonRecursive)?;
    fs::write(bench.root.join("new.txt"), b"new")?;
    entry.recv_timeout(Duration::from_secs(60))?;
    bench.watcher.watcher = Some(held);
    // If the fence waited for that adapter, this lets it go in the end, and the
    // time below shows it.
    let (finished, done) = mpsc::channel::<()>();
    let releaser = std::thread::spawn(move || {
        let _ = done.recv_timeout(Duration::from_secs(60));
        drop(release);
    });

    let before = Instant::now();
    bench.watcher.fence_policy(fenced);
    assert!(
        before.elapsed() < Duration::from_secs(30),
        "the fence waited for the adapter"
    );
    assert!(bench.watcher.retired(), "the adapter waits to be ended");
    let withdrawn = bench.watcher.continuity_updates(8);
    let update = withdrawn
        .iter()
        .find(|update| update.project == bench.project)
        .context("the other folder is reported")?;
    assert_eq!(update.continuity.gap_epoch, None);
    assert!(
        withdrawn
            .iter()
            .all(|update| update.continuity.gap_epoch.is_none())
    );

    drop(finished);
    bench.watcher.end_retired();
    releaser
        .join()
        .map_err(|_| anyhow::anyhow!("the releaser panicked"))?;
    assert!(!bench.watcher.retired());
    Ok(())
}

/// What one delivery changes: whether the folder counted a change, and how many
/// scans it asked for until it settled.
fn asks(bench: &mut Bench, deliver: impl FnOnce(&Bench) -> Result<()>) -> Result<(bool, usize)> {
    let (changes, requests) = (bench.state().changes, bench.requests.len());
    deliver(bench)?;
    let counted = bench.turn()?.changes > changes;
    bench.settle()?;
    Ok((counted, bench.requests.len() - requests))
}

/// A `.git` entry decides which repository a folder belongs to. Each kind of
/// change to it asks for one full scan, which needs no path, and the walk never
/// watches anything inside `.git`.
#[test]
fn a_git_marker_that_appears_changes_or_goes_asks_for_a_full_scan() -> Result<()> {
    let mut bench = Bench::new()?;
    let epoch = bench.settle()?;
    let marker = bench.root.join("nested/.git");

    fs::create_dir(&marker)?;
    fs::write(marker.join("HEAD"), b"ref: refs/heads/main\n")?;
    assert_eq!(
        asks(&mut bench, |bench| bench.move_notice(&marker))?,
        (true, 1)
    );
    assert!(!bench.watcher.watched.contains(&marker));
    assert_eq!(bench.settle()?, epoch, "nothing that is watched was lost");

    // A directory replaced by a marker file, as a new worktree does.
    fs::remove_dir_all(&marker)?;
    fs::write(&marker, b"gitdir: ../../elsewhere\n")?;
    let replaced = asks(&mut bench, |bench| {
        bench.move_notice(&marker)?;
        bench.move_notice(&marker)
    })?;
    assert_eq!(replaced, (true, 1));

    fs::write(&marker, b"gitdir: ../../another\n")?;
    assert_eq!(asks(&mut bench, |bench| bench.notice(&marker))?, (true, 1));

    fs::remove_file(&marker)?;
    assert_eq!(
        asks(&mut bench, |bench| bench.move_notice(&marker))?,
        (true, 1)
    );
    assert_eq!(bench.settle()?, epoch);
    Ok(())
}

/// Every Git command touches its own directory, and `HEAD` or `commondir`
/// lies inside it, where nothing is watched. Neither starts anything. They wait
/// for the periodic full scan.
#[test]
fn a_git_command_that_only_touches_its_directory_starts_nothing() -> Result<()> {
    let mut bench = Bench::new()?;
    for folder in [bench.root.clone(), bench.root.join("nested")] {
        fs::create_dir(folder.join(".git"))?;
        fs::write(folder.join(".git/HEAD"), b"ref: refs/heads/main\n")?;
        fs::write(folder.join(".git/commondir"), b"../main\n")?;
    }
    let epoch = bench.settle()?;
    for folder in [bench.root.clone(), bench.root.join("nested")] {
        let git = folder.join(".git");
        assert!(!bench.watcher.watched.contains(&git));
        fs::write(git.join("HEAD"), b"ref: refs/heads/other\n")?;
        assert_eq!(asks(&mut bench, |bench| bench.notice(&git))?, (false, 0));
    }
    assert_eq!(bench.settle()?, epoch);
    Ok(())
}

/// The planner never lists a branch whose own ignore rules are unavailable, so
/// removing its marker is not reported. The next periodic walk finds the
/// branch, as the next periodic full scan indexes it.
#[test]
fn removing_the_marker_of_a_withheld_branch_waits_for_the_periodic_walk() -> Result<()> {
    use airk_core::{
        identity::Incarnation,
        index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
        source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
    };
    let mut bench = Bench::new()?;
    let nested = bench.root.join("nested");
    fs::write(nested.join(".git"), b"gitdir: ../../elsewhere\n")?;
    let root = bench.root.to_str().context("UTF-8 fixture")?;
    let data = bench.base.join("data");
    let registration = ProjectRegistration::new(
        root.into(),
        data.to_str().context("UTF-8 fixture")?.into(),
        "source".into(),
    )?;
    let id = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
    let policy = SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
        owner_binding: registration.binding,
        namespace: "collections-1.4".into(),
        collection: "source".into(),
        epoch: CatalogRevision::INITIAL,
        roots: vec![SourceRoot {
            id,
            canonical_path: root.into(),
            aliases: vec![],
            owner: true,
        }],
        positive_includes: None,
        denies: vec![DenyRule {
            source_root_id: id,
            kind: PathScope::Subtree,
            path: "private".into(),
            rule_id: DenyId::from_identity(Incarnation::from_bytes([3; 16])),
            reason: DenyReason::Trim,
            created_epoch: CatalogRevision::INITIAL,
            size: None,
        }],
        generated_files: None,
    };
    // Before the first walk, so that nothing was registered without it.
    bench.watcher.install(Binding {
        source_policy: Some(policy),
        registration,
        epoch: 2,
        configuration_observed: true,
        additional_roots: vec![],
        remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
    })?;
    bench.settle()?;
    assert!(!bench.watcher.watched.contains(&nested));
    let (before, requests) = (bench.state().changes, bench.requests.len());

    fs::remove_file(nested.join(".git"))?;
    // Fewer turns than the ten seconds between walks.
    for _ in 0..8 {
        bench.turn()?;
    }
    assert_eq!(bench.state().changes, before);
    assert_eq!(bench.requests.len(), requests, "nothing starts at once");
    for _ in 0..400 {
        if bench.watcher.watched.contains(&nested) {
            break;
        }
        bench.turn()?;
    }
    assert!(bench.watcher.watched.contains(&nested));
    Ok(())
}

/// The folder `source` of the bench with an exclusion of its folder `secret`,
/// which does not exist when the watch begins. The list is what a scan saved.
struct Excluding {
    bench: Bench,
    list: Rc<std::cell::RefCell<Option<Vec<RememberedFolder>>>>,
    rule: airk_core::index_catalog::DenyId,
}

impl Excluding {
    fn new() -> Result<Self> {
        use airk_core::{
            identity::Incarnation,
            index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
            source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
        };
        let mut bench = Bench::new()?;
        let id = Incarnation::from_bytes([1; 16]);
        let rule = DenyId::from_identity(id);
        let source = SourceRootId::from_identity(id);
        let registration = (bench.watcher.entries[&bench.project].binding.registration).clone();
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(id),
            owner_binding: bench.project,
            namespace: "collections-1.4".into(),
            collection: registration.collection.clone(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: source,
                canonical_path: registration.root.clone(),
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: vec![DenyRule {
                source_root_id: source,
                kind: PathScope::Subtree,
                path: "secret".into(),
                rule_id: rule,
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            generated_files: None,
        };
        let list = Rc::new(std::cell::RefCell::new(Some(Vec::new())));
        let saved = list.clone();
        bench
            .watcher
            .read_remembered_with(Box::new(move |projects| {
                let list = saved.borrow().clone().context("the registry is busy")?;
                Ok(projects.iter().map(|_| list.clone()).collect())
            }));
        bench.watcher.install(Binding {
            remembered: crate::remembered_folders::known(Some(&policy), &[]),
            source_policy: Some(policy),
            registration,
            epoch: 2,
            configuration_observed: true,
            additional_roots: vec![],
        })?;
        Ok(Self { bench, list, rule })
    }

    /// `secret` appears with ignore files that nobody can read, and a scan saves
    /// which folder it is.
    fn learned(&self) -> Result<()> {
        use airk_store::service::registry::catalog::remembered::entry;
        let identity = |path: &Path| -> Result<_> {
            airk_ingest::remembered_folders::FolderIdentity::of(path)?.context("a folder")
        };
        let secret = self.bench.root.join("secret");
        fs::create_dir_all(secret.join("inner"))?;
        fs::write(secret.join(".airkignore"), b"\0\xff")?;
        fs::write(secret.join(".gitignore"), "[z-a]\n")?;
        let folder = entry(self.rule, &identity(&self.bench.root)?, &identity(&secret)?);
        *self.list.borrow_mut() = Some(vec![folder]);
        Ok(())
    }

    fn rename(&self) -> Result<()> {
        let (from, to) = (
            self.bench.root.join("secret"),
            self.bench.root.join("moved"),
        );
        fs::rename(&from, &to)?;
        self.bench.move_notice(&from)?;
        self.bench.move_notice(&to)
    }

    /// The watcher is through with a walk that saw the new name, and knows nothing
    /// of the folder behind it.
    fn stays_out(&mut self, case: &str) -> Result<()> {
        if let Err(error) = self.bench.settle() {
            let observed = &self.bench.watcher.observations[&self.bench.project];
            let traversal = observed.traversal.as_ref();
            anyhow::bail!("{case}: {error}: {:?} {traversal:?}", observed.failure);
        }
        assert!(self.bench.root.join("moved/.airkignore").exists());
        let observed = &self.bench.watcher.observations[&self.bench.project];
        assert_eq!(observed.failure, None, "{case}");
        let unread = observed.traversal.as_ref();
        assert!(
            unread.is_none_or(|unread| unread.incomplete_roots.is_empty()),
            "{case}"
        );
        let inside = |path: &&PathBuf| path.starts_with(self.bench.root.join("moved"));
        assert_eq!(
            self.bench.watcher.watched.iter().find(inside),
            None,
            "{case}"
        );
        Ok(())
    }
}

/// A scan learns which folder an exclusion means without any change of the
/// configuration. After a rename, the watcher neither reads the ignore files in it
/// nor watches it, also if it learned about the folder during a walk.
#[test]
fn a_folder_that_a_scan_learned_stays_out_after_a_rename() -> Result<()> {
    let mut at = Excluding::new()?;
    at.bench.settle()?;
    at.learned()?;
    at.rename()?;
    at.stays_out("learned between two walks")?;

    let mut at = Excluding::new()?;
    // More than one turn of the walk takes, listed before the folder. So the walk
    // has its list of excluded folders and has not come to this one.
    for n in 0..2_000 {
        fs::write(at.bench.root.join(format!("a{n}")), "")?;
    }
    at.bench.watcher.poll()?;
    assert!(
        at.bench
            .watcher
            .plan
            .as_ref()
            .is_some_and(|plan| plan.walk.is_some())
    );
    at.learned()?;
    at.rename()?;
    at.stays_out("learned during a walk")
}

/// As long as nobody can tell which folders are excluded, no walk begins or goes
/// on. The next answer sets it going again.
#[test]
fn no_walk_goes_on_while_the_excluded_folders_cannot_be_read() -> Result<()> {
    let mut at = Excluding::new()?;
    at.bench.settle()?;
    at.learned()?;
    let list = at.list.borrow_mut().take();
    at.rename()?;
    for _ in 0..40 {
        at.bench.turn()?;
        assert!(at.bench.watcher.plan.is_none());
    }
    *at.list.borrow_mut() = list;
    at.stays_out("read again")
}

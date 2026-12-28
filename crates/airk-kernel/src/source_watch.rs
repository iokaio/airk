// SPDX-License-Identifier: Apache-2.0
//! Bounded directory notifications. The service runs this on a supervised thread of
//! its own, so a stalled file system holds up that thread and not the service.
//! Directory planning reads ignore configuration through ingestion's scope adapter,
//! never source documents or derived indexes.
use crate::watcher::{
    self, Attachment, DirectoryWatcher, comparison_path, deliver, relevant, short_name,
};
use airk_core::{
    identity::Sha256Digest,
    remembered_folders::{RememberedFolder, follows},
    service::{ProjectBinding, ProjectRegistration},
    service_watch::{
        NATIVE_WATCH_PROVES_CONTINUITY, UnreadableDirectory, WatchBackend, WatchContinuity,
        WatchFailure, WatchTraversal,
    },
};
use airk_ingest::root_identity::{RootIdentity, roots_digest};
use anyhow::{Context, Result, ensure};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

fn policy_directory_allows(
    policy: &airk_core::source_policy::SourcePolicy,
    root: &Path,
    path: &Path,
    qualify: bool,
) -> Result<bool> {
    let root_text = root
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("non-UTF-8 watcher root"))?;
    let relative = below(path, root)
        .ok_or_else(|| anyhow::anyhow!("watcher path outside its root"))?
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("non-UTF-8 watcher path"))?
        .replace('\\', "/");
    let allowed =
        airk_ingest::permanent_policy::allows_checked(policy, root_text, &relative, true)?;
    if allowed && qualify {
        airk_ingest::permanent_policy::qualify_discovery_directory(policy, root_text, &relative)?;
    }
    Ok(allowed)
}

/// `path` relative to `root`, which may spell the same directories in another
/// case or with another prefix: a registered path has the directory's own
/// spelling, and a configured root its own.
fn below<'a>(path: &'a Path, root: &Path) -> Option<&'a Path> {
    path.strip_prefix(root).ok().or_else(|| {
        let root = comparison_path(root);
        path.ancestors()
            .find(|above| comparison_path(above) == root)
            .and_then(|above| path.strip_prefix(above).ok())
    })
}

/// Whether this process can create no further native directory watcher. Native
/// watching then stays stopped until the service restarts.
pub fn adapters_exhausted() -> bool {
    watcher::adapters_exhausted()
}

const MAX_PROJECTS: usize = 1024;
const MAX_BINDING_BYTES: usize = 8 * 1024 * 1024;
const MAX_DIRECTORIES: usize = airk_core::service_watch::MAX_WATCH_DIRECTORIES as usize;
const MAX_PROJECT_DIRECTORIES: usize =
    airk_core::service_watch::MAX_PROJECT_WATCH_DIRECTORIES as usize;
const MAX_PATH_BYTES: usize = 64 * 1024 * 1024;
const MAX_PROJECT_PATH_BYTES: usize = 16 * 1024 * 1024;
const MAX_SCAN_ENTRIES: usize = 262_144;
const MAX_DEPTH: usize = 64;
/// Roots whose identity one turn reads again.
const ROOT_CHECKS: usize = 32;
/// Directories that one turn registers, and those it looks at to find them.
const REGISTRATIONS: usize = 64;
const REGISTRATION_VISITS: usize = 4096;
/// Refused registrations that one walk tries under each root. The others are
/// uncovered as well and wait for the next walk, so a drive that supports no
/// notifications costs every folder one turn, however many directories it has.
const REFUSALS: usize = 64;
/// How long one turn waits for the native adapter to hand over what it received.
const CATCH_UP: Duration = Duration::from_millis(50);

pub struct Binding {
    pub source_policy: Option<airk_core::source_policy::SourcePolicy>,
    /// The folders that its exclusions remember, when the binding was made.
    pub remembered: airk_ingest::remembered_folders::RememberedFolders,
    pub registration: ProjectRegistration,
    pub epoch: u64,
    pub configuration_observed: bool,
    pub additional_roots: Vec<String>,
}
impl Binding {
    fn roots(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.registration.root.as_str())
            .chain(self.additional_roots.iter().map(String::as_str))
    }
    /// Whether a change of this path can change what this folder indexes.
    fn admits(&self, path: &Path, directory: bool) -> bool {
        self.roots().any(|root| {
            relevant(
                path,
                Path::new(root),
                Path::new(&self.registration.data_root),
            ) && self.source_policy.as_ref().is_none_or(|policy| {
                below(path, Path::new(root))
                    .and_then(Path::to_str)
                    .is_some_and(|relative| {
                        airk_ingest::permanent_policy::allows_checked(
                            policy,
                            root,
                            &relative.replace('\\', "/"),
                            directory,
                        )
                        .unwrap_or(true)
                    })
            })
        })
    }
    fn weight(&self) -> Result<usize> {
        Ok(serde_json::to_vec(&(
            &self.registration,
            self.epoch,
            self.configuration_observed,
            &self.additional_roots,
            &self.source_policy,
        ))?
        .len())
    }
}
pub struct Observation {
    pub project: ProjectBinding,
    pub epoch: u64,
    pub native_roots: u16,
    pub backend: WatchBackend,
    pub failure: Option<WatchFailure>,
    pub traversal: Option<WatchTraversal>,
}
/// One folder's continuity, sent when it changes.
pub struct ContinuityUpdate {
    pub project: ProjectBinding,
    pub epoch: u64,
    pub continuity: WatchContinuity,
}
/// The folder that this `.git` entry marks as a repository. The entry decides
/// which repository the folder's files belong to, and it can bring ignore rules,
/// so a scan has to look at that folder again. Nothing reads or watches the
/// entry itself here.
fn marked_folder(path: &Path) -> Option<&Path> {
    let marker = comparison_path(path).file_name()? == ".git";
    path.parent().filter(|_| marker)
}
/// An instant that makes the next plan due at once.
fn long_ago(now: Instant) -> Instant {
    now.checked_sub(Duration::from_secs(10)).unwrap_or(now)
}
pub struct Notice {
    pub project: ProjectBinding,
    pub epoch: u64,
    pub sequence: u64,
}
struct Dirty {
    first: Instant,
    last: Instant,
}
struct Entry {
    binding: Binding,
    weight: usize,
    dirty: Option<Dirty>,
    sequence: u64,
    inflight: Option<(u64, Instant)>,
    /// The unbroken watch over every configured root, and the root directories
    /// it is attached to.
    epoch: Option<(u64, Sha256Digest)>,
    /// The break that a later complete walk has to follow.
    broken: u64,
    /// A directory appeared here at this count. Until a later walk ends, what
    /// is saved inside it can go unnoticed.
    unwalked: Option<u64>,
    /// The watcher's change count when it last took up a notice for this folder.
    changes: u64,
    /// A finished job that waits for an empty queue.
    closing: Option<Sha256Digest>,
    closed: Option<Sha256Digest>,
    /// The first walk asked for its scan, or concluded that it cannot watch.
    announced: bool,
    reported: Option<WatchContinuity>,
}
impl Entry {
    /// The unbroken watch is over. A job closed under it says nothing about a
    /// later one, so neither its answer nor a waiting request is kept.
    fn end_epoch(&mut self) {
        self.epoch = None;
        self.closing = None;
        self.closed = None;
    }
    fn continuity(&self) -> WatchContinuity {
        WatchContinuity {
            gap_epoch: self.epoch.map(|(epoch, _)| epoch),
            changes: self.changes,
            pending: self.dirty.is_some() || self.inflight.is_some() || self.unwalked.is_some(),
            roots: self.epoch.map(|(_, roots)| roots),
            closed: self.closed,
        }
    }
}
struct RootTask {
    policy: Option<airk_core::source_policy::SourcePolicy>,
    remembered: airk_ingest::remembered_folders::RememberedFolders,
    project: ProjectBinding,
    index: usize,
    root: PathBuf,
    data: PathBuf,
}
struct Walk {
    task: RootTask,
    ignores: airk_ingest::source_scope::DirectoryIgnore,
    pending: Vec<(PathBuf, usize)>,
    queued_bytes: usize,
    cursor: Option<(PathBuf, usize, fs::ReadDir)>,
}
#[derive(Default)]
struct Plan {
    tasks: VecDeque<RootTask>,
    walk: Option<Walk>,
    wanted: BTreeSet<PathBuf>,
    path_bytes: usize,
    usage: BTreeMap<ProjectBinding, ProjectUsage>,
    failures: BTreeMap<ProjectBinding, Vec<Option<WatchFailure>>>,
    publishing: bool,
    published_after: Option<PathBuf>,
    /// Per root, how many registrations this plan saw refused, and the last.
    refusals: BTreeMap<PathBuf, (usize, PathBuf)>,
    /// The watcher's count when the walk started.
    breaks: u64,
    /// Folders in which this plan registered a directory. The walk may have
    /// missed what was created before that, so a further walk must confirm it.
    extended: BTreeSet<ProjectBinding>,
    /// Each identifiable root, until publication compares them.
    roots: Option<BTreeMap<PathBuf, RootIdentity>>,
    /// The spelling under which each of those roots is registered.
    spellings: BTreeMap<PathBuf, PathBuf>,
}
#[derive(Default)]
struct ProjectUsage {
    directories: usize,
    path_bytes: usize,
    entries: usize,
    traversal: WatchTraversal,
}

/// Whether a test refuses to register this directory.
#[cfg(test)]
type Refusal = Box<dyn Fn(&Path) -> bool>;

#[cfg(all(windows, feature = "test-support"))]
type TestEvents = Arc<std::sync::Mutex<Box<dyn FnMut(&notify::Event) + Send>>>;

/// Reads which folders the exclusions of these indexes remember now, in their
/// order. A scan can learn one at any time, and nothing else tells the watcher.
pub type ReadRemembered = Box<dyn Fn(&[ProjectBinding]) -> Result<Vec<Vec<RememberedFolder>>>>;

pub struct SourceWatcher {
    entries: BTreeMap<ProjectBinding, Entry>,
    weight: usize,
    #[cfg(all(windows, feature = "test-support"))]
    test_events: Option<TestEvents>,
    root_index: BTreeMap<PathBuf, BTreeSet<ProjectBinding>>,
    watcher: Option<DirectoryWatcher>,
    /// An adapter that this watcher gave up. Ending it can take seconds, so it
    /// waits here until the folders it served have been reported as no longer
    /// watched (see `end_retired`).
    retiring: Option<DirectoryWatcher>,
    receiver: Receiver<Vec<PathBuf>>,
    sender: SyncSender<Vec<PathBuf>>,
    /// Paths created, removed or renamed, which can change the directories to
    /// watch. A directory recreated at the same path needs a new native
    /// registration; the old one no longer reports anything.
    moved: Receiver<PathBuf>,
    moves: SyncSender<PathBuf>,
    overflow: Arc<AtomicBool>,
    /// When a turn last found the queue empty. `None` while notices are known
    /// to wait in it, or to have been lost.
    emptied: Option<Instant>,
    topology: Arc<AtomicBool>,
    notice_after: Option<ProjectBinding>,
    watched: BTreeSet<PathBuf>,
    /// Per root, where the next walk resumes trying refused directories.
    retry_after: BTreeMap<PathBuf, PathBuf>,
    #[cfg(test)]
    refuse: Option<Refusal>,
    /// A test's own count of abandoned adapters.
    #[cfg(all(test, windows))]
    abandoned: Option<&'static std::sync::atomic::AtomicUsize>,
    /// Replacing a whole root need not produce any event, because nothing
    /// watches its parent.
    root_identities: BTreeMap<PathBuf, RootIdentity>,
    /// For each of those configured roots, the spelling of its registration,
    /// and the way back. They differ at most in case.
    root_spellings: BTreeMap<PathBuf, PathBuf>,
    spelled_roots: BTreeMap<PathBuf, PathBuf>,
    roots_checked: Option<PathBuf>,
    plan: Option<Plan>,
    refresh: Instant,
    observations: BTreeMap<ProjectBinding, Observation>,
    force_rebind: bool,
    clock: Box<dyn Fn() -> Instant>,
    read_remembered: Option<ReadRemembered>,
    /// Counts breaks and new directories, to order them against walks.
    breaks: u64,
    /// Numbers of the last unbroken watch and the last change notice. Neither
    /// is ever used again by this watcher, not even for a reinstalled folder.
    epochs: u64,
    changes: u64,
    proves_continuity: bool,
}
impl Default for SourceWatcher {
    fn default() -> Self {
        Self::new()
    }
}
impl SourceWatcher {
    pub fn new() -> Self {
        Self::with_clock(Box::new(Instant::now))
    }
    fn with_clock(clock: Box<dyn Fn() -> Instant>) -> Self {
        let (sender, receiver) = mpsc::sync_channel(256);
        let (moves, moved) = mpsc::sync_channel(256);
        let now = clock();
        let mut engine = Self {
            entries: BTreeMap::new(),
            weight: 0,
            #[cfg(all(windows, feature = "test-support"))]
            test_events: None,
            root_index: BTreeMap::new(),
            watcher: None,
            receiver,
            sender,
            moved,
            moves,
            overflow: Arc::new(AtomicBool::new(false)),
            emptied: None,
            topology: Arc::new(AtomicBool::new(false)),
            retiring: None,
            notice_after: None,
            watched: BTreeSet::new(),
            retry_after: BTreeMap::new(),
            read_remembered: None,
            #[cfg(test)]
            refuse: None,
            #[cfg(all(test, windows))]
            abandoned: None,
            root_identities: BTreeMap::new(),
            root_spellings: BTreeMap::new(),
            spelled_roots: BTreeMap::new(),
            roots_checked: None,
            plan: None,
            refresh: now,
            observations: BTreeMap::new(),
            force_rebind: false,
            clock,
            breaks: 0,
            epochs: 0,
            changes: 0,
            proves_continuity: NATIVE_WATCH_PROVES_CONTINUITY,
        };
        engine.connect();
        engine
    }
    fn connect(&mut self) {
        let sender = self.sender.clone();
        let overflow = self.overflow.clone();
        let topology = self.topology.clone();
        let moves = self.moves.clone();
        #[cfg(all(windows, feature = "test-support"))]
        let test_events = self.test_events.clone();
        let handler = move |event: notify::Result<notify::Event>| {
            #[cfg(all(windows, feature = "test-support"))]
            if let Some(observer) = &test_events
                && let Ok(event) = &event
            {
                observer.lock().unwrap()(event);
            }
            if let Ok(event) = &event
                && matches!(
                    event.kind,
                    notify::EventKind::Create(_)
                        | notify::EventKind::Remove(_)
                        | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                        | notify::EventKind::Any
                        | notify::EventKind::Other
                )
            {
                topology.store(true, Ordering::Release);
                if event
                    .paths
                    .iter()
                    .any(|path| moves.try_send(path.clone()).is_err())
                {
                    overflow.store(true, Ordering::Release);
                }
            }
            deliver(&sender, &overflow, event)
        };
        #[cfg(all(test, windows))]
        if let Some(abandoned) = self.abandoned {
            self.watcher = DirectoryWatcher::counted(handler, abandoned).ok();
            return;
        }
        let config = notify::Config::default().with_follow_symlinks(false);
        self.watcher = DirectoryWatcher::new(handler, config).ok();
    }
    #[cfg(all(windows, feature = "test-support"))]
    pub fn with_test_clock(clock: impl Fn() -> Instant + 'static) -> Self {
        Self::with_clock(Box::new(clock))
    }

    #[cfg(all(windows, feature = "test-support"))]
    pub fn observe_test_windows_events(
        &mut self,
        observer: impl FnMut(&notify::Event) + Send + 'static,
    ) {
        assert!(
            self.watched.is_empty(),
            "install before the first watch turn"
        );
        self.test_events = Some(Arc::new(std::sync::Mutex::new(Box::new(observer))));
        self.connect();
    }

    pub fn install(&mut self, binding: Binding) -> Result<bool> {
        binding.registration.validate()?;
        if let Some(policy) = &binding.source_policy {
            policy.validate()?;
            ensure!(
                policy.owner_binding == binding.registration.binding
                    && policy.collection == binding.registration.collection,
                "watch policy belongs to another native index"
            );
        }
        ensure!(binding.additional_roots.len() <= 16, "too many watch roots");
        let mut roots = BTreeSet::new();
        for root in binding.roots() {
            ensure!(
                !root.is_empty()
                    && root.len() <= 4096
                    && !root.chars().any(char::is_control)
                    && Path::new(root).is_absolute()
                    && roots.insert(root),
                "invalid watch root binding"
            );
        }
        let weight = binding.weight()?;
        let project = binding.registration.binding;
        let previously_installed = self.entries.contains_key(&project);
        self.remove(project);
        if !binding.configuration_observed {
            // Unknown native policy is not a successful empty policy. Do not
            // construct ignore matchers, traverse sources or admit event work.
            if previously_installed {
                self.revoke_watch_backend();
            }
            self.observations.insert(
                project,
                Observation {
                    project,
                    epoch: binding.epoch,
                    native_roots: 0,
                    backend: WatchBackend::PeriodicFallback,
                    failure: Some(WatchFailure::MetadataUnavailable),
                    traversal: None,
                },
            );
            return Ok(false);
        }
        if self.entries.len() >= MAX_PROJECTS || self.weight + weight > MAX_BINDING_BYTES {
            self.observations.insert(
                project,
                Observation {
                    project,
                    epoch: binding.epoch,
                    native_roots: 0,
                    backend: WatchBackend::PeriodicFallback,
                    failure: Some(WatchFailure::RootLimit),
                    traversal: None,
                },
            );
            return Ok(false);
        }
        self.weight += weight;
        self.entries.insert(
            project,
            Entry {
                binding,
                weight,
                // The service asks for a scan when it first sees an enabled
                // folder. The watcher asks once its first walk is conclusive.
                dirty: None,
                sequence: 0,
                inflight: None,
                epoch: None,
                broken: self.breaks,
                unwalked: None,
                changes: 0,
                closing: None,
                closed: None,
                announced: false,
                reported: None,
            },
        );
        self.rebuild_index();
        self.plan = None;
        self.refresh = long_ago((self.clock)());
        Ok(true)
    }
    fn revoke_watch_backend(&mut self) {
        // A shared directory can have several policy owners. Retire the owned
        // backend rather than guessing which handles an unknown policy permits.
        // Remaining qualified bindings replan through the existing bounded loop.
        self.retire_adapter();
        self.plan = None;
        for _ in 0..256 {
            if self.receiver.try_recv().is_err() {
                break;
            }
        }
        self.overflow.store(false, Ordering::Release);
        self.topology.store(false, Ordering::Release);
        self.force_rebind = false;
        while self.moved.try_recv().is_ok() {}
        self.break_continuity(|_| true);
        let now = (self.clock)();
        for (project, entry) in &mut self.entries {
            Self::dirty(entry, now);
            self.observations.insert(
                *project,
                Observation {
                    project: *project,
                    epoch: entry.binding.epoch,
                    native_roots: 0,
                    backend: WatchBackend::PeriodicFallback,
                    failure: Some(WatchFailure::BackendUnavailable),
                    traversal: None,
                },
            );
        }
    }
    /// Give the adapter up and end every folder's proven watch. The adapter is
    /// kept until `end_retired`, so that the caller can first report what
    /// `continuity_updates` now returns.
    pub fn retire_adapter(&mut self) {
        self.break_continuity(|_| true);
        if let Some(watcher) = self.watcher.take() {
            // An earlier one that is still kept ends here; the caller reported
            // its withdrawal when it was retired.
            self.retiring = Some(watcher);
        }
        self.watched.clear();
    }
    /// Whether an adapter waits for `end_retired`.
    pub fn retired(&self) -> bool {
        self.retiring.is_some()
    }
    /// End the adapter that `retire_adapter` kept. This can block for seconds.
    pub fn end_retired(&mut self) {
        drop(self.retiring.take());
    }
    /// Ask `read` which folders are excluded in each turn that walks.
    pub fn read_remembered_with(&mut self, read: ReadRemembered) {
        self.read_remembered = Some(read);
    }
    /// Whether the walks know every folder that an exclusion remembers. No walk
    /// starts or goes on without that, or it could look into an excluded folder
    /// that was renamed.
    fn knows_remembered(&mut self, now: Instant) -> bool {
        let Some(read) = &self.read_remembered else {
            return true;
        };
        let excluding: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| {
                let policy = entry.binding.source_policy.as_ref();
                policy.is_some_and(|policy| policy.denies.iter().any(follows))
            })
            .map(|(project, _)| *project)
            .collect();
        if excluding.is_empty() {
            return true;
        }
        let lists = match read(&excluding) {
            Ok(lists) if lists.len() == excluding.len() => lists,
            _ => return false,
        };
        for (project, saved) in excluding.iter().zip(lists) {
            let Some(entry) = self.entries.get_mut(project) else {
                continue;
            };
            let binding = &mut entry.binding;
            let later = crate::remembered_folders::known(binding.source_policy.as_ref(), &saved);
            if !binding.remembered.renew(&later) {
                binding.remembered = later;
                self.plan = None;
                self.refresh = long_ago(now);
            }
        }
        true
    }
    /// Withdraw source authority before native policy changes or requalification.
    /// Repeated fences for an already absent binding do not disrupt other roots.
    pub fn fence_policy(&mut self, project: ProjectBinding) {
        let previously_installed = self.entries.contains_key(&project);
        self.remove(project);
        if previously_installed {
            self.revoke_watch_backend();
        }
    }
    pub fn remove(&mut self, project: ProjectBinding) {
        if let Some(entry) = self.entries.remove(&project) {
            self.weight = self.weight.saturating_sub(entry.weight);
            self.rebuild_index();
            self.plan = None;
            self.refresh = long_ago((self.clock)());
        }
        self.observations.remove(&project);
    }
    fn rebuild_index(&mut self) {
        self.root_index.clear();
        for (id, entry) in &self.entries {
            for root in entry.binding.roots() {
                self.root_index
                    .entry(comparison_path(Path::new(root)))
                    .or_default()
                    .insert(*id);
            }
        }
    }
    fn dirty(entry: &mut Entry, now: Instant) {
        if let Some(dirty) = entry.dirty.as_mut() {
            dirty.last = now;
        } else {
            entry.dirty = Some(Dirty {
                first: now,
                last: now,
            });
        }
    }
    pub fn acknowledge(&mut self, project: ProjectBinding, epoch: u64, sequence: u64) {
        if let Some(entry) = self.entries.get_mut(&project)
            && entry.binding.epoch == epoch
            && entry
                .inflight
                .is_some_and(|(pending, _)| pending == sequence)
        {
            entry.inflight = None;
        }
    }
    /// End the proven watch of the matching folders. Only a complete walk that
    /// starts after this can begin another one.
    fn break_continuity(&mut self, matches: impl Fn(&ProjectBinding) -> bool) {
        self.breaks += 1;
        for (project, entry) in &mut self.entries {
            if matches(project) {
                entry.end_epoch();
                entry.broken = self.breaks;
            }
        }
    }
    fn projects_containing(&self, path: &Path) -> BTreeSet<ProjectBinding> {
        comparison_path(path)
            .ancestors()
            .take(128)
            .filter_map(|ancestor| self.root_index.get(ancestor))
            .flatten()
            .copied()
            .collect()
    }
    /// Folders that lie above, at or below this path.
    fn projects_touching(&self, path: &Path) -> BTreeSet<ProjectBinding> {
        let normalized = comparison_path(path);
        let mut projects = self.projects_containing(path);
        projects.extend(
            self.root_index
                .iter()
                .filter(|(root, _)| root.starts_with(&normalized))
                .flat_map(|(_, projects)| projects.iter().copied()),
        );
        projects
    }
    /// Ask for a report once every notice received so far has been taken up.
    /// The caller sends this after the job ended, so the answer follows it.
    pub fn close(&mut self, project: ProjectBinding, job: Sha256Digest) {
        if let Some(entry) = self.entries.get_mut(&project) {
            entry.closing = Some(job);
        }
    }
    /// Read a bounded number of root identities again. A root that changed, or
    /// cannot be checked, is no longer the directory that is being watched.
    fn verify_roots(&mut self, now: Instant) {
        use std::ops::Bound::{Excluded, Unbounded};
        let due = self
            .root_identities
            .range::<PathBuf, _>((
                self.roots_checked.as_ref().map_or(Unbounded, Excluded),
                Unbounded,
            ))
            .take(ROOT_CHECKS)
            .map(|(root, known)| (root.clone(), known.clone()))
            .collect::<Vec<_>>();
        self.roots_checked = (due.len() == ROOT_CHECKS)
            .then(|| due.last().map(|(root, _)| root.clone()))
            .flatten();
        for (root, known) in due {
            self.verify_root(&root, &known, now);
        }
    }
    fn verify_root(&mut self, root: &Path, known: &RootIdentity, now: Instant) {
        if !RootIdentity::of(root).is_ok_and(|found| found.same(known)) {
            self.root_identities.remove(root);
            self.forget_directories(&BTreeSet::from([comparison_path(root)]));
            self.refresh = long_ago(now);
        }
    }
    /// Take up the directories that appeared, disappeared or were replaced.
    /// Each needs another walk. A removed directory's registration is dead even
    /// if the same path exists again, so forget it and what lay below it. A
    /// rename arrives as its old path, then its new one.
    fn take_moves(&mut self, now: Instant) {
        let moved = self.moved.try_iter().take(256).collect::<Vec<_>>();
        if moved.is_empty() {
            return;
        }
        // The notice may spell the path in another case than the walk did.
        let names = moved
            .iter()
            .map(|path| comparison_path(path))
            .collect::<BTreeSet<_>>();
        let gone = self
            .watched
            .iter()
            .map(|watched| comparison_path(watched))
            .filter(|watched| names.contains(watched))
            .collect::<BTreeSet<_>>();
        if !gone.is_empty() {
            self.forget_directories(&gone);
            self.refresh = long_ago(now);
        }
        for path in moved {
            if gone.contains(&comparison_path(&path)) {
                continue;
            }
            // No directory to watch, but a change that only a scan resolves.
            if let Some(folder) = marked_folder(&path) {
                self.changes += 1;
                for project in self.projects_containing(folder) {
                    let entry = self.entries.get_mut(&project).unwrap();
                    if entry.binding.admits(folder, true) {
                        Self::dirty(entry, now);
                        entry.changes = self.changes;
                    }
                }
                continue;
            }
            // A short name does not say which registration it means.
            if cfg!(windows) && short_name(&path) {
                self.overflow.store(true, Ordering::Release);
            }
            if fs::symlink_metadata(&path).is_ok_and(|value| value.is_dir()) {
                self.breaks += 1;
                for project in self.projects_containing(&path) {
                    let entry = self.entries.get_mut(&project).unwrap();
                    entry.unwalked = Some(self.breaks);
                }
                self.refresh = long_ago(now);
            }
        }
    }
    /// Drop the registrations at and below these normalized paths, and end the
    /// proven watch of every folder they belong to.
    fn forget_directories(&mut self, gone: &BTreeSet<PathBuf>) {
        let dead = self
            .watched
            .iter()
            .filter(|watched| {
                comparison_path(watched)
                    .ancestors()
                    .any(|above| gone.contains(above))
            })
            .cloned()
            .collect::<Vec<_>>();
        for path in &dead {
            if let Some(watcher) = self.watcher.as_mut() {
                let _ = watcher.unwatch(path);
            }
            self.watched.remove(path);
        }
        let projects = gone
            .iter()
            .flat_map(|path| self.projects_touching(path))
            .collect::<BTreeSet<_>>();
        self.break_continuity(|project| projects.contains(project));
    }
    /// The folders and root positions that a directory belongs to.
    fn roots_over(&self, path: &Path) -> Vec<(ProjectBinding, usize, PathBuf)> {
        let normalized = comparison_path(path);
        let mut found = Vec::new();
        for ancestor in normalized.ancestors().take(128) {
            for project in self.root_index.get(ancestor).into_iter().flatten() {
                for (index, root) in self.entries[project].binding.roots().enumerate() {
                    if comparison_path(Path::new(root)) == ancestor {
                        found.push((*project, index, ancestor.to_path_buf()));
                    }
                }
            }
        }
        found
    }
    /// The only place that registers a directory.
    fn register(&mut self, path: &Path) -> bool {
        #[cfg(test)]
        if self.refuse.as_ref().is_some_and(|refuse| refuse(path)) {
            return false;
        }
        let registered = self
            .watcher
            .as_mut()
            .is_some_and(|watcher| watcher.watch(path, RecursiveMode::NonRecursive).is_ok());
        if registered {
            self.watched.insert(path.into());
        }
        registered
    }
    /// End the adapter as a failure of its own would.
    #[cfg(all(windows, any(test, feature = "test-support")))]
    pub fn fail_adapter(&self) {
        if let Some(watcher) = &self.watcher {
            watcher.fail();
        }
    }
    /// The adapter's terminal failure. No event reports it, and nothing that the
    /// adapter covered is covered any longer.
    fn require_adapter(&self) -> Result<()> {
        if let Some(watcher) = &self.watcher {
            watcher::health(watcher).context("the directory watcher has stopped")?;
        }
        Ok(())
    }
    /// An error ends this watcher. Its successor has another identity, so no
    /// evidence from this one supports anything later.
    pub fn poll(&mut self) -> Result<()> {
        self.require_adapter()?;
        let now = (self.clock)();
        // A notice can still wait inside the adapter, where this queue does not
        // show it. Nothing is said about the queue until that is ruled out.
        let caught_up = match self.watcher.as_mut() {
            Some(watcher) => watcher::caught_up(watcher, CATCH_UP)
                .context("the directory watcher has stopped")?,
            None => true,
        };
        if self.overflow.swap(false, Ordering::AcqRel) {
            // Anything can have been lost, including the replacement of a
            // watched directory, so every registration is made again.
            self.force_rebind = true;
            self.break_continuity(|_| true);
            for (project, entry) in &mut self.entries {
                Self::dirty(entry, now);
                self.observations.insert(
                    *project,
                    Observation {
                        project: *project,
                        epoch: entry.binding.epoch,
                        native_roots: 0,
                        backend: WatchBackend::PeriodicFallback,
                        failure: Some(WatchFailure::EventOverflow),
                        traversal: None,
                    },
                );
            }
            self.plan = None;
            self.refresh = long_ago(now);
        }
        if self.topology.swap(false, Ordering::AcqRel) {
            self.refresh = long_ago(now);
        }
        self.verify_roots(now);
        self.take_moves(now);
        self.emptied = None;
        for _ in 0..16 {
            let Ok(paths) = self.receiver.try_recv() else {
                self.emptied = caught_up.then_some(now);
                break;
            };
            self.changes += 1;
            let mut touched = Vec::new();
            for path in paths {
                // A directory's own timestamp repeats what its watch reports,
                // or belongs to an ignored tree. It is no file change.
                let directory = fs::symlink_metadata(&path).is_ok_and(|value| value.is_dir());
                let marked = marked_folder(&path);
                // Every Git command touches its own directory. One that appeared
                // or went away has been taken up as a move.
                if marked.is_some() && directory {
                    continue;
                }
                let normalized = comparison_path(&path);
                let projects = normalized
                    .ancestors()
                    .take(128)
                    .filter_map(|ancestor| self.root_index.get(ancestor))
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>();
                for project in projects {
                    let entry = self.entries.get_mut(&project).unwrap();
                    if entry
                        .binding
                        .admits(marked.unwrap_or(&path), marked.is_some())
                    {
                        Self::dirty(entry, now);
                        if !directory {
                            entry.changes = self.changes;
                        }
                    }
                }
                // Only this root can have been replaced. A parent that watches
                // it also reports every change of its timestamp. The notice
                // has the registered spelling; the check reads the configured
                // root.
                if let Some(root) = self.spelled_roots.get(&path)
                    && let Some(known) = self.root_identities.get(root)
                {
                    touched.push((root.clone(), known.clone()));
                }
            }
            for (root, known) in touched {
                self.verify_root(&root, &known, now);
            }
        }
        if self.overflow.load(Ordering::Acquire) {
            self.emptied = None;
        }
        if self.emptied.is_some() {
            for entry in self.entries.values_mut() {
                entry.closed = entry.closing.take().or(entry.closed);
            }
        }
        let walks = match &self.plan {
            Some(plan) => !plan.publishing,
            None => now.duration_since(self.refresh) >= Duration::from_secs(10),
        };
        if walks && !self.knows_remembered(now) {
            return Ok(());
        }
        if self.plan.is_none() && now.duration_since(self.refresh) >= Duration::from_secs(10) {
            self.refresh = now;
            if self.watcher.is_none() {
                self.connect();
            }
            if self.watcher.is_some() {
                let mut tasks = VecDeque::new();
                let mut failures = BTreeMap::new();
                for (project, entry) in &self.entries {
                    failures.insert(
                        *project,
                        vec![None; 1 + entry.binding.additional_roots.len()],
                    );
                    for (index, root) in entry.binding.roots().enumerate() {
                        tasks.push_back(RootTask {
                            policy: entry.binding.source_policy.clone(),
                            remembered: entry.binding.remembered.clone(),
                            project: *project,
                            index,
                            root: PathBuf::from(root),
                            data: PathBuf::from(&entry.binding.registration.data_root),
                        });
                    }
                }
                self.plan = Some(Plan {
                    tasks,
                    walk: None,
                    wanted: BTreeSet::new(),
                    path_bytes: 0,
                    usage: BTreeMap::new(),
                    failures,
                    publishing: false,
                    published_after: None,
                    refusals: BTreeMap::new(),
                    breaks: self.breaks,
                    extended: BTreeSet::new(),
                    roots: Some(BTreeMap::new()),
                    spellings: BTreeMap::new(),
                });
            } else {
                self.break_continuity(|_| true);
                for (project, entry) in &mut self.entries {
                    if !std::mem::replace(&mut entry.announced, true) {
                        Self::dirty(entry, now);
                    }
                    self.observations.insert(
                        *project,
                        Observation {
                            project: *project,
                            epoch: entry.binding.epoch,
                            native_roots: 0,
                            backend: WatchBackend::PeriodicFallback,
                            failure: Some(WatchFailure::BackendUnavailable),
                            traversal: None,
                        },
                    );
                }
            }
        }
        if let Some(plan) = self.plan.as_mut()
            && (plan.publishing || plan.step()?)
        {
            let plan = self.plan.take().unwrap();
            self.plan = self.publish_plan(plan)?;
        }
        Ok(())
    }
    fn publish_plan(&mut self, mut plan: Plan) -> Result<Option<Plan>> {
        plan.publishing = true;
        let now = (self.clock)();
        if let Some(roots) = plan.roots.take() {
            let replaced = self
                .root_identities
                .iter()
                .filter(|(root, known)| !roots.get(*root).is_some_and(|found| found.same(known)))
                .map(|(root, _)| comparison_path(root))
                .collect::<BTreeSet<_>>();
            self.root_identities = roots;
            self.spelled_roots = plan
                .spellings
                .iter()
                .map(|(root, spelling)| (spelling.clone(), root.clone()))
                .collect();
            self.root_spellings = std::mem::take(&mut plan.spellings);
            if !replaced.is_empty() {
                self.forget_directories(&replaced);
            }
        }
        if let Some(watcher) = self.watcher.as_mut() {
            let removals = self
                .watched
                .iter()
                .filter(|path| self.force_rebind || !plan.wanted.contains(*path))
                .take(64)
                .cloned()
                .collect::<Vec<_>>();
            for path in &removals {
                let _ = watcher.unwatch(path);
                self.watched.remove(path);
                // Ignore configuration outside a watched root can shrink the
                // admitted directory scope without producing a native event.
                // Reconcile the existing source receipt just as for additions.
                let normalized = comparison_path(path);
                let projects = normalized
                    .ancestors()
                    .take(128)
                    .filter_map(|ancestor| self.root_index.get(ancestor))
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>();
                for project in projects {
                    Self::dirty(self.entries.get_mut(&project).unwrap(), now);
                }
            }
            if !removals.is_empty() {
                return Ok(Some(plan));
            }
            // Every old registration is gone. A loss they still reported is the
            // one this renewal answers: it needs a scan but not another renewal.
            if std::mem::take(&mut self.force_rebind) && self.overflow.swap(false, Ordering::AcqRel)
            {
                for entry in self.entries.values_mut() {
                    Self::dirty(entry, now);
                }
            }
            if !self.register_batch(&mut plan)? {
                return Ok(Some(plan));
            }
        }
        self.force_rebind = false;
        // A root with more refusals than one walk tries resumes after the last.
        self.retry_after = std::mem::take(&mut plan.refusals)
            .into_iter()
            .filter(|(_, (refused, _))| *refused >= REFUSALS)
            .map(|(root, (_, last))| (root, last))
            .collect();
        let mut confirm = false;
        let mut detached = BTreeSet::new();
        for (project, entry) in &mut self.entries {
            let failures = plan.failures.get_mut(project).unwrap();
            entry.unwalked = entry.unwalked.filter(|seen| *seen > plan.breaks);
            let can_begin = entry.epoch.is_none() && plan.breaks >= entry.broken;
            let mut attachment_proven = true;
            // Check roots before announcing coverage, even on a turn that
            // registered a descendant and must defer opening the epoch.
            if can_begin
                && self.proves_continuity
                && entry.binding.configuration_observed
                && failures.iter().all(Option::is_none)
                && let Some(watcher) = &self.watcher
            {
                for (index, root) in entry.binding.roots().enumerate() {
                    let path = Path::new(root);
                    let Some(known) = self.root_identities.get(path) else {
                        continue;
                    };
                    let spelling = self.root_spellings.get(path).map_or(path, PathBuf::as_path);
                    match watcher::attached(watcher, spelling, known)
                        .context("the directory watcher has stopped")?
                    {
                        Attachment::Attached => (),
                        Attachment::Unidentified => attachment_proven = false,
                        Attachment::Detached => {
                            failures[index] = Some(WatchFailure::BackendUnavailable);
                            detached.insert(path.to_path_buf());
                        }
                    }
                }
            }
            let covered =
                entry.binding.configuration_observed && failures.iter().all(Option::is_none);
            let extended = plan.extended.contains(project);
            let identified = entry
                .binding
                .roots()
                .map(|root| self.root_identities.get(Path::new(root)))
                .collect::<Option<Vec<_>>>()
                .filter(|_| covered && self.proves_continuity)
                .map(roots_digest);
            let provable = identified.is_some();
            // Every request below is a scan. A folder that can be vouched for
            // asks once its unbroken watch begins, because only a scan that
            // starts after that counts. Any other asks for its first walk and
            // whenever directories were added.
            let request = if let Some(roots) = identified.filter(|_| !extended) {
                let begins = can_begin && attachment_proven;
                if begins {
                    self.epochs += 1;
                    entry.epoch = Some((self.epochs, roots));
                }
                begins
            } else {
                entry.end_epoch();
                confirm |= provable;
                (extended && entry.announced) || (!provable && !entry.announced)
            };
            if request {
                entry.announced = true;
                Self::dirty(entry, now);
            }
            let native = if entry.binding.configuration_observed {
                failures.iter().filter(|failure| failure.is_none()).count() as u16
            } else {
                0
            };
            let complete = usize::from(native) == failures.len();
            self.observations.insert(
                *project,
                Observation {
                    project: *project,
                    epoch: entry.binding.epoch,
                    native_roots: native,
                    backend: if complete {
                        WatchBackend::Native
                    } else {
                        WatchBackend::PeriodicFallback
                    },
                    failure: failures.iter().flatten().copied().next().or_else(|| {
                        (!entry.binding.configuration_observed)
                            .then_some(WatchFailure::MetadataUnavailable)
                    }),
                    traversal: Some({
                        let mut traversal =
                            plan.usage.remove(project).unwrap_or_default().traversal;
                        traversal.incomplete_roots = failures
                            .iter()
                            .enumerate()
                            .filter_map(|(index, failure)| {
                                failure.is_some().then_some(index as u16)
                            })
                            .collect();
                        traversal
                    }),
                },
            );
        }
        if confirm || !detached.is_empty() {
            self.refresh = long_ago(now);
        }
        for root in detached {
            self.root_identities.remove(&root);
            self.forget_directories(&BTreeSet::from([comparison_path(&root)]));
        }
        Ok(None)
    }
    /// Register the plan's next directories. A refused one leaves its folders
    /// without cover and the plan where it was. True once none is left.
    fn register_batch(&mut self, plan: &mut Plan) -> Result<bool> {
        use std::ops::Bound::{Excluded, Unbounded};
        let mut tried = 0;
        let paths = plan
            .wanted
            .range::<PathBuf, _>((
                plan.published_after.as_ref().map_or(Unbounded, Excluded),
                Unbounded,
            ))
            .take(REGISTRATION_VISITS)
            .cloned()
            .collect::<Vec<_>>();
        for path in &paths {
            if tried == REGISTRATIONS {
                return Ok(false);
            }
            plan.published_after = Some(path.clone());
            if self.watched.contains(path) {
                continue;
            }
            let roots = self.roots_over(path);
            let due = roots.iter().any(|(_, _, root)| {
                plan.refusals
                    .get(root)
                    .is_none_or(|(refused, _)| *refused < REFUSALS)
                    && self.retry_after.get(root).is_none_or(|after| path > after)
            });
            if due {
                tried += 1;
                if self.register(path) {
                    plan.extended
                        .extend(roots.iter().map(|(project, _, _)| *project));
                    continue;
                }
                // A stopped adapter refuses everything, which says nothing
                // about these directories.
                self.require_adapter()?;
            }
            for (project, index, root) in roots {
                plan.failures.get_mut(&project).unwrap()[index] =
                    Some(WatchFailure::BackendUnavailable);
                if due {
                    let refused = plan.refusals.entry(root).or_insert((0, PathBuf::new()));
                    *refused = (refused.0 + 1, path.clone());
                }
            }
        }
        Ok(paths.len() < REGISTRATION_VISITS)
    }
    /// When this watcher last found its queue empty. `None` while notices wait
    /// in it: an earlier closing report then supports nothing.
    pub fn emptied(&self) -> Option<Instant> {
        self.emptied
    }
    /// Folders whose continuity differs from what was last sent.
    pub fn continuity_updates(&mut self, limit: usize) -> Vec<ContinuityUpdate> {
        let mut updates = Vec::new();
        for (project, entry) in &mut self.entries {
            let continuity = entry.continuity();
            if updates.len() < limit && entry.reported != Some(continuity) {
                entry.reported = Some(continuity);
                updates.push(ContinuityUpdate {
                    project: *project,
                    epoch: entry.binding.epoch,
                    continuity,
                });
            }
        }
        updates
    }
    pub fn observations(&mut self, limit: usize) -> Vec<Observation> {
        let ids = self
            .observations
            .keys()
            .take(limit.min(32))
            .copied()
            .collect::<Vec<_>>();
        ids.into_iter()
            .filter_map(|id| self.observations.remove(&id))
            .collect()
    }
    pub fn notices(&mut self, limit: usize) -> Result<Vec<Notice>> {
        let now = (self.clock)();
        let mut output = Vec::new();
        let mut ids = self
            .entries
            .keys()
            .filter(|id| self.notice_after.is_none_or(|after| **id > after))
            .copied()
            .collect::<Vec<_>>();
        ids.extend(
            self.entries
                .keys()
                .filter(|id| self.notice_after.is_some_and(|after| **id <= after))
                .copied(),
        );
        for project in ids {
            let entry = self.entries.get_mut(&project).unwrap();
            if output.len() >= limit.min(32) {
                break;
            }
            if let Some((sequence, sent)) = entry.inflight.as_mut() {
                if now.duration_since(*sent) >= Duration::from_secs(1) {
                    *sent = now;
                    output.push(Notice {
                        project,
                        epoch: entry.binding.epoch,
                        sequence: *sequence,
                    });
                }
            } else if entry.dirty.as_ref().is_some_and(|dirty| {
                now.duration_since(dirty.last) >= Duration::from_secs(2)
                    || now.duration_since(dirty.first) >= Duration::from_secs(30)
            }) {
                entry.sequence = entry
                    .sequence
                    .checked_add(1)
                    .filter(|sequence| *sequence <= i64::MAX as u64)
                    .ok_or_else(|| anyhow::anyhow!("source watcher event sequence exhausted"))?;
                entry.dirty = None;
                entry.inflight = Some((entry.sequence, now));
                output.push(Notice {
                    project,
                    epoch: entry.binding.epoch,
                    sequence: entry.sequence,
                });
            }
        }
        self.notice_after = output
            .last()
            .map(|notice| notice.project)
            .or(self.notice_after);
        Ok(output)
    }
    pub fn pending_count(&self) -> u16 {
        self.entries
            .values()
            .filter(|entry| entry.dirty.is_some() || entry.inflight.is_some())
            .count() as u16
    }
    /// Close native notifications and retain one reconciliation cursor for
    /// every bound scope. Debounced/queued hints are covered without claiming
    /// that transient watcher buffers are restorable execution state.
    /// A caller that reports continuity retires the adapter and reports that
    /// first; otherwise the adapter ends here.
    pub fn checkpoint_notices(&mut self) -> Result<Vec<Notice>> {
        ensure!(
            self.entries.len() <= 1024,
            "source checkpoint roster exceeds capacity"
        );
        self.retire_adapter();
        self.end_retired();
        self.plan = None;
        let mut notices = Vec::with_capacity(self.entries.len());
        for (project, entry) in &mut self.entries {
            entry.sequence = entry
                .sequence
                .checked_add(1)
                .filter(|sequence| *sequence <= i64::MAX as u64)
                .ok_or_else(|| anyhow::anyhow!("source checkpoint sequence exhausted"))?;
            notices.push(Notice {
                project: *project,
                epoch: entry.binding.epoch,
                sequence: entry.sequence,
            });
        }
        self.entries.clear();
        self.root_index.clear();
        self.observations.clear();
        Ok(notices)
    }
    pub fn counts(&self) -> (u16, u16) {
        (self.watched.len() as u16, self.entries.len() as u16)
    }
}

impl Plan {
    fn unreadable(&mut self, path: PathBuf, reason: &'static str) {
        let walk = self.walk.as_ref().unwrap();
        let traversal = &mut self.usage.entry(walk.task.project).or_default().traversal;
        let root = walk.task.index as u16;
        if !traversal.incomplete_roots.contains(&root) {
            traversal.incomplete_roots.push(root);
        }
        traversal.push(UnreadableDirectory {
            root,
            path: path.to_string_lossy().into_owned(),
            reason: reason.into(),
        });
        self.fail(WatchFailure::RootUnavailable);
    }
    fn fail(&mut self, failure: WatchFailure) {
        if let Some(walk) = self.walk.as_ref() {
            self.failures.get_mut(&walk.task.project).unwrap()[walk.task.index] = Some(failure);
        }
        self.walk = None;
    }
    fn step(&mut self) -> Result<bool> {
        let until = Instant::now() + Duration::from_millis(50);
        for _ in 0..512 {
            if Instant::now() >= until {
                break;
            }
            if self.walk.is_none() {
                let Some(task) = self.tasks.pop_front() else {
                    return Ok(true);
                };
                let root = task.root.clone();
                let bytes = root.as_os_str().len();
                // Root availability is independent of ignore metadata. In
                // particular, a missing root must not become a metadata failure
                // merely because constructing its ignore matcher canonicalizes it.
                // A root without a readable identity is still watched, but
                // nothing is claimed for it.
                // The root is registered under its directory's own spelling.
                // One that differs in case could also come from a link above
                // the root, which is refused.
                let available = watch_directory(&root).and_then(|spelling| {
                    if spelling != root {
                        plain_ancestors(&root)?;
                    }
                    Ok(spelling)
                });
                if let Ok(spelling) = &available
                    && let (Ok(identity), Some(roots)) = (RootIdentity::of(&root), &mut self.roots)
                {
                    roots.insert(root.clone(), identity);
                    self.spellings.insert(root.clone(), spelling.clone());
                }
                if let Err(error) = available {
                    self.failures.get_mut(&task.project).unwrap()[task.index] =
                        Some(WatchFailure::RootUnavailable);
                    let traversal = &mut self.usage.entry(task.project).or_default().traversal;
                    traversal.incomplete_roots.push(task.index as u16);
                    traversal.push(UnreadableDirectory {
                        root: task.index as u16,
                        path: root.to_string_lossy().into_owned(),
                        reason: directory_failure(&error).into(),
                    });
                    continue;
                }
                let ignores = match airk_ingest::source_scope::DirectoryIgnore::with_source_policy(
                    &root,
                    task.policy.as_ref(),
                    &task.remembered,
                ) {
                    Ok(ignores) => ignores,
                    Err(_) => {
                        self.failures.get_mut(&task.project).unwrap()[task.index] =
                            Some(WatchFailure::MetadataUnavailable);
                        continue;
                    }
                };
                self.walk = Some(Walk {
                    ignores,
                    task,
                    pending: vec![(root, 0)],
                    queued_bytes: bytes,
                    cursor: None,
                });
            }
            let project = self.walk.as_ref().unwrap().task.project;
            if self.usage.entry(project).or_default().entries >= MAX_SCAN_ENTRIES {
                self.fail(WatchFailure::ScanEntryLimit);
                continue;
            }
            let walk = self.walk.as_mut().unwrap();
            if let Some((directory, depth, reader)) = walk.cursor.as_mut() {
                match reader.next() {
                    None => {
                        walk.cursor = None;
                    }
                    Some(Err(error)) => {
                        let path = directory.clone();
                        self.unreadable(path, directory_error(&error));
                    }
                    Some(Ok(entry)) => {
                        self.usage.entry(project).or_default().entries += 1;
                        let path = entry.path();
                        if let Some(policy) = &walk.task.policy {
                            match policy_directory_allows(policy, &walk.task.root, &path, false) {
                                Ok(true) => (),
                                Ok(false) => continue,
                                Err(_) => {
                                    self.fail(WatchFailure::MetadataUnavailable);
                                    continue;
                                }
                            }
                        }
                        if !relevant(&path, &walk.task.root, &walk.task.data) {
                            continue;
                        }
                        let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
                        // This is a potential directory: ignored subtrees do not
                        // need even child type metadata. Its parent was admitted
                        // before the matcher can load that parent's rules.
                        match walk.ignores.stays_out(&path, is_directory) {
                            Ok(true) => continue,
                            Ok(false) => (),
                            Err(_) => {
                                self.fail(WatchFailure::MetadataUnavailable);
                                continue;
                            }
                        }
                        match entry.file_type() {
                            Ok(kind) if kind.is_dir() && !kind.is_symlink() => {
                                let bytes = path.as_os_str().len();
                                let usage = self.usage.entry(project).or_default();
                                let failure = if *depth >= MAX_DEPTH {
                                    Some(WatchFailure::DepthLimit)
                                } else if bytes > 4096 {
                                    Some(WatchFailure::PathLengthLimit)
                                } else if usage.directories + walk.pending.len()
                                    >= MAX_PROJECT_DIRECTORIES
                                {
                                    Some(WatchFailure::ProjectDirectoryLimit)
                                } else if usage.path_bytes + walk.queued_bytes + bytes
                                    > MAX_PROJECT_PATH_BYTES
                                {
                                    Some(WatchFailure::ProjectPathBytesLimit)
                                } else if self.path_bytes + walk.queued_bytes + bytes
                                    > MAX_PATH_BYTES
                                {
                                    Some(WatchFailure::GlobalPathBytesLimit)
                                } else {
                                    None
                                };
                                if let Some(failure) = failure {
                                    self.fail(failure);
                                } else {
                                    walk.pending.push((path, *depth + 1));
                                    walk.queued_bytes += bytes;
                                }
                            }
                            Err(error) => {
                                let path = directory.clone();
                                self.unreadable(path, directory_error(&error));
                            }
                            _ => {}
                        }
                    }
                }
            } else if let Some((path, depth)) = walk.pending.pop() {
                if let Some(policy) = &walk.task.policy {
                    match policy_directory_allows(policy, &walk.task.root, &path, true) {
                        Ok(true) => (),
                        Ok(false) => continue,
                        Err(_) => {
                            self.fail(WatchFailure::MetadataUnavailable);
                            continue;
                        }
                    }
                }
                walk.queued_bytes = walk.queued_bytes.saturating_sub(path.as_os_str().len());
                let bytes = path.as_os_str().len();
                let usage = self.usage.entry(project).or_default();
                let failure = if usage.directories >= MAX_PROJECT_DIRECTORIES {
                    Some(WatchFailure::ProjectDirectoryLimit)
                } else if usage.path_bytes + bytes > MAX_PROJECT_PATH_BYTES {
                    Some(WatchFailure::ProjectPathBytesLimit)
                } else if !self.wanted.contains(&path) && self.wanted.len() >= MAX_DIRECTORIES {
                    Some(WatchFailure::GlobalDirectoryLimit)
                } else if !self.wanted.contains(&path) && self.path_bytes + bytes > MAX_PATH_BYTES {
                    Some(WatchFailure::GlobalPathBytesLimit)
                } else {
                    None
                };
                if let Some(failure) = failure {
                    self.fail(failure);
                    continue;
                }
                // The walk keeps the configured root's spelling, which its
                // policy and ignore rules name. The registration has the
                // directory's own.
                let spelling = match watch_directory(&path) {
                    Ok(spelling) => spelling,
                    Err(error) => {
                        self.unreadable(path, directory_failure(&error));
                        continue;
                    }
                };
                match fs::read_dir(&path) {
                    Ok(reader) => {
                        let usage = self.usage.entry(project).or_default();
                        usage.directories += 1;
                        usage.path_bytes += bytes;
                        let added = spelling.as_os_str().len();
                        if self.wanted.insert(spelling) {
                            self.path_bytes += added;
                        }
                        walk.cursor = Some((path, depth, reader));
                    }
                    Err(error) => self.unreadable(path, directory_error(&error)),
                }
            } else {
                self.walk = None;
            }
        }
        Ok(false)
    }
}

/// Admit a directory to watch, and return the spelling to register it under:
/// the directory's own, in the form of `path`. It differs from `path` at most in
/// case.
fn watch_directory(path: &Path) -> Result<PathBuf> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "redirected watch directory"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "redirected watch directory"
        );
    }
    let canonical = path.canonicalize()?;
    ensure!(
        comparison_path(&canonical) == comparison_path(path),
        "aliased watch directory"
    );
    Ok(spelled_like(canonical, path))
}

/// Refuse a path with a link or junction above it. A root spelled in another
/// case than its directory could reach that directory through a link named like
/// its target in a case-sensitive folder, which the case-blind comparison of
/// `watch_directory` does not see.
fn plain_ancestors(path: &Path) -> Result<()> {
    for ancestor in path
        .ancestors()
        .skip(1)
        .filter(|ancestor| ancestor.file_name().is_some())
    {
        let metadata = fs::symlink_metadata(ancestor)?;
        ensure!(
            !metadata.file_type().is_symlink(),
            "redirected watch directory"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "redirected watch directory"
            );
        }
    }
    Ok(())
}

/// `canonical`, as `canonicalize` gave it, with the `\\?\` prefix only if `path`
/// has one.
#[cfg(windows)]
fn spelled_like(canonical: PathBuf, path: &Path) -> PathBuf {
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
    };
    let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let verbatim = wide(r"\\?\");
    if path
        .as_os_str()
        .encode_wide()
        .take(4)
        .eq(verbatim.iter().copied())
    {
        return canonical;
    }
    let units = canonical.as_os_str().encode_wide().collect::<Vec<_>>();
    if let Some(share) = units.strip_prefix(wide(r"\\?\UNC\").as_slice()) {
        let mut spelled = wide(r"\\");
        spelled.extend_from_slice(share);
        return OsString::from_wide(&spelled).into();
    }
    match units.strip_prefix(verbatim.as_slice()) {
        Some(rest) => OsString::from_wide(rest).into(),
        None => canonical,
    }
}
#[cfg(not(windows))]
fn spelled_like(canonical: PathBuf, _path: &Path) -> PathBuf {
    canonical
}

fn directory_failure(error: &anyhow::Error) -> &'static str {
    error
        .downcast_ref::<std::io::Error>()
        .map(directory_error)
        .unwrap_or("redirected")
}

fn directory_error(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "not_found",
        std::io::ErrorKind::PermissionDenied => "permission_denied",
        _ => "io_error",
    }
}

#[cfg(test)]
mod continuity_tests;
#[cfg(test)]
mod tests;

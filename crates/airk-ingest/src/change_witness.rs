// SPDX-License-Identifier: Apache-2.0
//! Decision 88: the turn change witness for a Workbench write folder.
//!
//! The baseline is a stat-only walk taken before the agent receives input. It
//! hashes only "hot" files, whose modification time is within the coarse
//! timestamp window of the baseline start. A background pass then hashes the
//! remaining baseline files and accepts a hash only when the file still has
//! its baseline size and modification time. Settlement walks again after the
//! agent's process tree has drained and reports added, modified and removed
//! files. The walk applies the indexer's own rules (`WitnessRules`), never
//! follows links or junctions, and reads through the indexer's no-follow,
//! root-contained reader. No file content outlives this module.

use crate::source_scope::{WitnessClass, WitnessRules};
use airk_core::{
    identity::Sha256Digest,
    source_policy::SourcePolicy,
    workbench_records::{BeforeUnavailable, CoverageLimit, LineCounts, WorkspaceChangeKind},
};
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

/// File systems with 1–2 s timestamps can keep a same-size edit's time.
pub const COARSE_TIMESTAMP_WINDOW: Duration = Duration::from_secs(2);

/// Budgets approved for decision 88.
#[derive(Clone, Copy, Debug)]
pub struct WitnessLimits {
    pub files: usize,
    pub baseline_time: Duration,
    pub settlement_time: Duration,
    /// Bytes hashed for the before state, baseline and background together.
    pub before_bytes: u64,
    /// Bytes hashed at settlement.
    pub settlement_bytes: u64,
    pub line_file_bytes: usize,
    pub line_hashes: usize,
    pub edit_distance: usize,
    pub rows: usize,
}

impl Default for WitnessLimits {
    fn default() -> Self {
        Self {
            files: 20_000,
            baseline_time: Duration::from_secs(3),
            settlement_time: Duration::from_secs(10),
            before_bytes: 256 << 20,
            settlement_bytes: 256 << 20,
            line_file_bytes: 1 << 20,
            line_hashes: 2_000_000,
            edit_distance: 10_000,
            rows: airk_core::workbench_records::MAX_WORKSPACE_CHANGE_ROWS,
        }
    }
}

/// The folder a witness observes and the rules it applies.
#[derive(Clone, Debug)]
pub struct WitnessFolder {
    /// Canonical source root that contains the write folder.
    pub source_root: PathBuf,
    /// Write folder relative to the source root, with normal components only.
    pub write_folder: PathBuf,
    /// The service's private data, never observed.
    pub data_dir: Option<PathBuf>,
    pub policy: Option<SourcePolicy>,
}

impl WitnessFolder {
    /// Slash-separated write folder relative to the source root.
    pub fn write_folder_text(&self) -> Result<String> {
        Ok(self
            .write_folder
            .to_str()
            .context("non-UTF-8 write folder")?
            .replace('\\', "/"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    size: u64,
    modified: Option<SystemTime>,
}

impl Stat {
    fn of(path: &Path) -> std::io::Result<Self> {
        let metadata = path.symlink_metadata()?;
        Ok(Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }

    /// True when the time is unknown or no earlier than `since` minus the
    /// coarse timestamp window.
    fn recent(self, since: SystemTime) -> bool {
        let floor = since
            .checked_sub(COARSE_TIMESTAMP_WINDOW)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        self.modified.is_none_or(|modified| modified >= floor)
    }
}

#[derive(Clone, Debug)]
enum Before {
    Pending,
    Hashed {
        sha256: [u8; 32],
        lines: Option<Arc<[u64]>>,
    },
    Unavailable(BeforeUnavailable),
}

#[derive(Clone, Debug)]
struct Entry {
    stat: Stat,
    sensitive: bool,
    before: Before,
}

/// Counts and limits from one walk.
#[derive(Clone, Debug, Default)]
struct Walked {
    files: BTreeMap<String, (Stat, bool)>,
    ignored: u32,
    links: u32,
    unreadable: u32,
    /// Branches left out because their own ignore rules cannot be established.
    withheld: BTreeSet<PathBuf>,
    limits: BTreeSet<CoverageLimit>,
}

impl Walked {
    fn complete(&self) -> bool {
        self.limits.is_empty() && self.unreadable == 0 && self.withheld.is_empty()
    }
}

fn walk(folder: &WitnessFolder, max_files: usize, deadline: Instant) -> Result<Walked> {
    let rules = Arc::new(Mutex::new(WitnessRules::new(
        &folder.source_root,
        folder.data_dir.as_deref(),
        folder.policy.as_ref(),
    )?));
    let mut walked = Walked::default();
    let mut start = folder.source_root.clone();
    // The write folder's own ancestors decide whether it is observable at all.
    {
        let mut rules = rules.lock().map_err(|_| anyhow::anyhow!("witness rules"))?;
        let mut relative = PathBuf::new();
        for part in folder.write_folder.components() {
            relative.push(part);
            start.push(part);
            match rules.classify(&relative, true)? {
                WitnessClass::Ignored => {
                    walked.ignored += 1;
                    return Ok(walked);
                }
                WitnessClass::Withheld => {
                    walked.withheld = rules.withheld();
                    return Ok(walked);
                }
                WitnessClass::Admitted | WitnessClass::Sensitive => (),
            }
        }
    }
    let counters = Arc::new(Mutex::new((0u32, 0u32, 0u32)));
    let filter_rules = rules.clone();
    let filter_counters = counters.clone();
    let root = folder.source_root.clone();
    let mut builder = ignore::WalkBuilder::new(&start);
    builder
        .standard_filters(false)
        .follow_links(false)
        .sort_by_file_name(|left, right| left.cmp(right))
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            let mut counters = filter_counters
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(kind) = entry.file_type() else {
                counters.2 += 1;
                return false;
            };
            if kind.is_symlink() {
                // Links and junctions are never followed out of the root.
                counters.1 += 1;
                return false;
            }
            let Ok(relative) = entry.path().strip_prefix(&root) else {
                counters.2 += 1;
                return false;
            };
            let class = filter_rules
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .classify(relative, kind.is_dir());
            match class {
                Ok(WitnessClass::Ignored) => {
                    counters.0 += 1;
                    false
                }
                // The rules name the branch, so its entries are not counted.
                Ok(WitnessClass::Withheld) => false,
                Ok(WitnessClass::Admitted | WitnessClass::Sensitive) => true,
                Err(_) => {
                    counters.2 += 1;
                    false
                }
            }
        });
    for entry in builder.build() {
        if Instant::now() >= deadline {
            walked.limits.insert(CoverageLimit::Time);
            break;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                walked.unreadable += 1;
                continue;
            }
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        if walked.files.len() >= max_files {
            walked.limits.insert(CoverageLimit::Files);
            break;
        }
        let relative = entry
            .path()
            .strip_prefix(&folder.source_root)
            .context("witness entry escaped its source root")?;
        let Some(text) = relative.to_str() else {
            walked.unreadable += 1;
            continue;
        };
        let text = text.replace('\\', "/");
        let sensitive = rules
            .lock()
            .map_err(|_| anyhow::anyhow!("witness rules"))?
            .classify(relative, false)?
            == WitnessClass::Sensitive;
        match Stat::of(entry.path()) {
            Ok(stat) => {
                walked.files.insert(text, (stat, sensitive));
            }
            Err(_) => walked.unreadable += 1,
        }
    }
    let (ignored, links, unreadable) = *counters
        .lock()
        .map_err(|_| anyhow::anyhow!("witness counters"))?;
    walked.ignored += ignored;
    walked.links += links;
    walked.unreadable += unreadable;
    walked.withheld = rules
        .lock()
        .map_err(|_| anyhow::anyhow!("witness rules"))?
        .withheld();
    Ok(walked)
}

struct Read {
    sha256: [u8; 32],
    lines: Option<Arc<[u64]>>,
    stat: Stat,
}

/// Read one file through the indexer's no-follow reader. The stat taken
/// before and after the read brackets it; `lines` is kept only for text.
fn read_file(
    root: &Path,
    relative: &str,
    budget: u64,
    line_file_bytes: usize,
    line_room: usize,
) -> std::result::Result<Read, ReadFailure> {
    let path = root.join(relative);
    let before = Stat::of(&path).map_err(|_| ReadFailure::Unreadable)?;
    if before.size > budget {
        return Err(ReadFailure::Budget);
    }
    let limit = usize::try_from(before.size).map_err(|_| ReadFailure::Budget)?;
    let bytes = crate::source_read::read(root, &path, limit, limit.saturating_add(1))
        .map_err(|_| ReadFailure::Unreadable)?;
    let after = Stat::of(&path).map_err(|_| ReadFailure::Unreadable)?;
    if after != before || bytes.len() as u64 != before.size {
        return Err(ReadFailure::Changed);
    }
    let lines = (bytes.len() <= line_file_bytes && !bytes.contains(&0))
        .then(|| std::str::from_utf8(&bytes).ok().map(line_hashes))
        .flatten()
        .filter(|lines| lines.len() <= line_room)
        .map(Arc::from);
    Ok(Read {
        sha256: Sha256::digest(&bytes).into(),
        lines,
        stat: before,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadFailure {
    Budget,
    Unreadable,
    Changed,
}

fn line_hashes(text: &str) -> Vec<u64> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
        .into_iter()
        .map(|line| {
            // FNV-1a over the line without its carriage return.
            let line = line.strip_suffix('\r').unwrap_or(line);
            line.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
            })
        })
        .collect()
}

/// Lines added and removed between two line-hash sequences, by Myers'
/// shortest edit script. `None` when the edit distance exceeds `max`.
pub(crate) fn line_counts(before: &[u64], after: &[u64], max: usize) -> Option<LineCounts> {
    let prefix = before
        .iter()
        .zip(after)
        .take_while(|(left, right)| left == right)
        .count();
    let (before, after) = (&before[prefix..], &after[prefix..]);
    let suffix = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let a = &before[..before.len() - suffix];
    let b = &after[..after.len() - suffix];
    let (n, m) = (a.len() as isize, b.len() as isize);
    let total = (n + m) as usize;
    let distance = if n == 0 || m == 0 {
        total
    } else {
        let max_d = total.min(max) as isize;
        let offset = max_d + 1;
        let mut v = vec![0isize; (2 * max_d + 3) as usize];
        let mut found = None;
        'outer: for d in 0..=max_d {
            let mut k = -d;
            while k <= d {
                let index = (k + offset) as usize;
                let mut x = if k == -d || (k != d && v[index - 1] < v[index + 1]) {
                    v[index + 1]
                } else {
                    v[index - 1] + 1
                };
                let mut y = x - k;
                while x < n && y < m && a[x as usize] == b[y as usize] {
                    x += 1;
                    y += 1;
                }
                v[index] = x;
                if x >= n && y >= m {
                    found = Some(d as usize);
                    break 'outer;
                }
                k += 2;
            }
        }
        found?
    };
    if distance > max {
        return None;
    }
    // distance = removed + added, and n - removed = m - added.
    let removed = (distance + a.len()).checked_sub(b.len())? / 2;
    let added = distance - removed;
    Some(LineCounts {
        added: u32::try_from(added).ok()?,
        removed: u32::try_from(removed).ok()?,
    })
}

/// The stat-only snapshot taken before the agent receives input.
pub struct Baseline {
    folder: WitnessFolder,
    started: SystemTime,
    entries: BTreeMap<String, Entry>,
    walked_complete: bool,
    limits: BTreeSet<CoverageLimit>,
    links: u32,
    unreadable: u32,
    withheld: BTreeSet<PathBuf>,
    hashed_bytes: u64,
    line_hashes: usize,
    limits_config: WitnessLimits,
}

/// One change, in the indexer's exact source-root-relative spelling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub change: WorkspaceChangeKind,
    pub sensitive: bool,
    pub before_sha256: Option<Sha256Digest>,
    pub before_unavailable: Option<BeforeUnavailable>,
    pub after_sha256: Option<Sha256Digest>,
    pub lines: Option<LineCounts>,
}

/// Settlement result. `changes` holds at most `rows` entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settlement {
    pub changes: Vec<Change>,
    pub added: u32,
    pub modified: u32,
    pub removed: u32,
    pub unlisted: u32,
    pub compared: u32,
    pub ignored: u32,
    pub unreadable: u32,
    pub links_not_followed: u32,
    pub limits: BTreeSet<CoverageLimit>,
}

impl Baseline {
    /// Walk the write folder, recording size and modification time, and hash
    /// only the hot files. `started` is the baseline's wall-clock start.
    pub fn take(folder: WitnessFolder, limits: WitnessLimits, started: SystemTime) -> Result<Self> {
        let deadline = Instant::now() + limits.baseline_time;
        let walked = walk(&folder, limits.files, deadline)?;
        let walked_complete = walked.complete();
        let mut baseline = Self {
            started,
            entries: walked
                .files
                .into_iter()
                .map(|(path, (stat, sensitive))| {
                    (
                        path,
                        Entry {
                            stat,
                            sensitive,
                            before: Before::Pending,
                        },
                    )
                })
                .collect(),
            walked_complete,
            limits: walked.limits,
            links: walked.links,
            unreadable: walked.unreadable,
            withheld: walked.withheld,
            hashed_bytes: 0,
            line_hashes: 0,
            limits_config: limits,
            folder,
        };
        if baseline.unreadable > 0 || !baseline.withheld.is_empty() {
            baseline.limits.insert(CoverageLimit::Unreadable);
        }
        let hot = baseline
            .entries
            .iter()
            // Privacy-excluded files are never read: stat only.
            .filter(|(_, entry)| !entry.sensitive && entry.stat.recent(started))
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>();
        for path in hot {
            if Instant::now() >= deadline {
                baseline.limits.insert(CoverageLimit::Time);
                break;
            }
            baseline.hash_one(&path);
        }
        Ok(baseline)
    }

    pub fn folder(&self) -> &WitnessFolder {
        &self.folder
    }

    pub fn files(&self) -> usize {
        self.entries.len()
    }

    fn pending(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, entry)| !entry.sensitive && matches!(entry.before, Before::Pending))
            .map(|(path, _)| path.clone())
            .collect()
    }

    fn hash_one(&mut self, path: &str) {
        let Some(entry) = self.entries.get(path) else {
            return;
        };
        let expected = entry.stat;
        let room = self
            .limits_config
            .before_bytes
            .saturating_sub(self.hashed_bytes);
        let line_room = self
            .limits_config
            .line_hashes
            .saturating_sub(self.line_hashes);
        let result = read_file(
            &self.folder.source_root,
            path,
            room,
            self.limits_config.line_file_bytes,
            line_room,
        );
        self.record(path, expected, result);
    }

    fn record(
        &mut self,
        path: &str,
        expected: Stat,
        result: std::result::Result<Read, ReadFailure>,
    ) {
        let before = match result {
            Ok(read) if read.stat == expected => {
                self.hashed_bytes += read.stat.size;
                self.line_hashes += read.lines.as_ref().map_or(0, |lines| lines.len());
                Before::Hashed {
                    sha256: read.sha256,
                    lines: read.lines,
                }
            }
            Ok(_) | Err(ReadFailure::Changed) => {
                Before::Unavailable(BeforeUnavailable::ChangedBeforeHashed)
            }
            Err(ReadFailure::Budget) => Before::Unavailable(BeforeUnavailable::Budget),
            Err(ReadFailure::Unreadable) => {
                // A file that no longer has its baseline stat changed first.
                if Stat::of(&self.folder.source_root.join(path)).ok() != Some(expected) {
                    Before::Unavailable(BeforeUnavailable::ChangedBeforeHashed)
                } else {
                    Before::Unavailable(BeforeUnavailable::Unreadable)
                }
            }
        };
        if let Some(entry) = self.entries.get_mut(path)
            && matches!(entry.before, Before::Pending)
        {
            entry.before = before;
        }
    }

    /// Hash the remaining baseline files while the agent runs. The caller
    /// runs this at low priority inside its resource admission and sets
    /// `stop` at settlement. `admitted` is polled between files; a false
    /// value pauses briefly. Files left unhashed report the budget reason.
    pub fn hash_in_background(
        baseline: &Mutex<Self>,
        stop: &AtomicBool,
        admitted: &dyn Fn() -> bool,
    ) -> Result<()> {
        let (root, pending, limits) = {
            let baseline = baseline.lock().map_err(|_| anyhow::anyhow!("baseline"))?;
            (
                baseline.folder.source_root.clone(),
                baseline.pending(),
                baseline.limits_config,
            )
        };
        for path in pending {
            while !admitted() {
                if stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            let (expected, room, line_room) = {
                let baseline = baseline.lock().map_err(|_| anyhow::anyhow!("baseline"))?;
                let Some(entry) = baseline.entries.get(&path) else {
                    continue;
                };
                (
                    entry.stat,
                    limits.before_bytes.saturating_sub(baseline.hashed_bytes),
                    limits.line_hashes.saturating_sub(baseline.line_hashes),
                )
            };
            // Read without holding the lock, so settlement can stop us.
            let result = read_file(&root, &path, room, limits.line_file_bytes, line_room);
            baseline
                .lock()
                .map_err(|_| anyhow::anyhow!("baseline"))?
                .record(&path, expected, result);
        }
        Ok(())
    }

    /// Walk again after the agent's process tree has drained and diff.
    pub fn settle(&mut self) -> Result<Settlement> {
        let limits = self.limits_config;
        let deadline = Instant::now() + limits.settlement_time;
        let walked = walk(&self.folder, limits.files, deadline)?;
        let mut settlement = Settlement {
            ignored: walked.ignored,
            links_not_followed: walked.links.max(self.links),
            // Both walks leave the same branch out, and it is one unchecked branch.
            unreadable: walked.unreadable
                + self.unreadable
                + u32::try_from(self.withheld.union(&walked.withheld).count()).unwrap_or(u32::MAX),
            limits: self.limits.clone(),
            ..Settlement::default()
        };
        settlement.limits.extend(walked.limits.iter().copied());
        if walked.unreadable > 0 {
            settlement.limits.insert(CoverageLimit::Unreadable);
        }
        let mut settled_bytes = 0u64;
        let mut changes = Vec::new();
        for (path, (stat, sensitive)) in &walked.files {
            if Instant::now() >= deadline {
                settlement.limits.insert(CoverageLimit::Time);
                settlement.unlisted += 1;
                continue;
            }
            let base = self.entries.get(path);
            let suspect = base.is_none_or(|base| {
                base.stat != *stat || base.stat.recent(self.started) || stat.recent(self.started)
            });
            if !suspect {
                settlement.compared += 1;
                continue;
            }
            if *sensitive || base.is_some_and(|base| base.sensitive) {
                // Privacy-excluded files are never read or hashed: the stat
                // alone gives the path and change kind.
                settlement.compared += 1;
                let change = match base {
                    None if self.walked_complete => Some(WorkspaceChangeKind::Added),
                    Some(base) if base.stat != *stat => Some(WorkspaceChangeKind::Modified),
                    None | Some(_) => {
                        // Unknown baseline, or the same stat inside the
                        // coarse window: without reading it cannot be decided.
                        settlement.unlisted += 1;
                        settlement.limits.insert(CoverageLimit::Unreadable);
                        None
                    }
                };
                if let Some(change) = change {
                    changes.push(Change {
                        path: path.clone(),
                        change,
                        sensitive: true,
                        before_sha256: None,
                        before_unavailable: None,
                        after_sha256: None,
                        lines: None,
                    });
                }
                continue;
            }
            let room = limits.settlement_bytes.saturating_sub(settled_bytes);
            let after = match read_file(
                &self.folder.source_root,
                path,
                room,
                limits.line_file_bytes,
                usize::MAX,
            ) {
                Ok(read) => read,
                Err(failure) => {
                    settlement.unlisted += 1;
                    match failure {
                        ReadFailure::Budget => settlement.limits.insert(CoverageLimit::Bytes),
                        _ => {
                            settlement.unreadable += 1;
                            settlement.limits.insert(CoverageLimit::Unreadable)
                        }
                    };
                    continue;
                }
            };
            settled_bytes += after.stat.size;
            settlement.compared += 1;
            let sensitive = *sensitive || base.is_some_and(|base| base.sensitive);
            match base {
                None if self.walked_complete => {
                    changes.push(Change {
                        path: path.clone(),
                        change: WorkspaceChangeKind::Added,
                        sensitive,
                        before_sha256: None,
                        before_unavailable: None,
                        after_sha256: Some(Sha256Digest::from_bytes(after.sha256)),
                        lines: after.lines.as_ref().and_then(|lines| {
                            Some(LineCounts {
                                added: u32::try_from(lines.len()).ok()?,
                                removed: 0,
                            })
                        }),
                    });
                }
                None => settlement.unlisted += 1,
                Some(base) => match &base.before {
                    Before::Hashed { sha256, .. } if *sha256 == after.sha256 => {}
                    Before::Hashed { sha256, lines } => changes.push(Change {
                        path: path.clone(),
                        change: WorkspaceChangeKind::Modified,
                        sensitive,
                        before_sha256: Some(Sha256Digest::from_bytes(*sha256)),
                        before_unavailable: None,
                        after_sha256: Some(Sha256Digest::from_bytes(after.sha256)),
                        lines: lines.as_ref().zip(after.lines.as_ref()).and_then(
                            |(before, after)| line_counts(before, after, limits.edit_distance),
                        ),
                    }),
                    unknown if base.stat != *stat => changes.push(Change {
                        path: path.clone(),
                        change: WorkspaceChangeKind::Modified,
                        sensitive,
                        before_sha256: None,
                        before_unavailable: Some(unavailable(unknown)),
                        after_sha256: Some(Sha256Digest::from_bytes(after.sha256)),
                        lines: None,
                    }),
                    unknown => {
                        // Same stat inside the coarse window, with no before
                        // hash: the file may or may not have changed.
                        settlement.unlisted += 1;
                        settlement.limits.insert(match unavailable(unknown) {
                            BeforeUnavailable::Unreadable => CoverageLimit::Unreadable,
                            _ => CoverageLimit::Bytes,
                        });
                    }
                },
            }
        }
        let walk_complete = walked.complete();
        for (path, base) in &self.entries {
            if walked.files.contains_key(path) {
                continue;
            }
            // A branch that this walk withheld says nothing about its files, so it
            // is not entered here either. It is already counted once as unread.
            if self
                .folder
                .source_root
                .join(path)
                .ancestors()
                .any(|ancestor| walked.withheld.contains(ancestor))
            {
                continue;
            }
            // A regular file still at this exact path was reclassified (an
            // ignore rule changed) or lay beyond an incomplete walk: never a
            // removal. A link, junction or directory in its place, or a link
            // in place of an ancestor folder, is a removal of the file.
            if regular_file_with_spelling(&self.folder.source_root, path) {
                if walk_complete {
                    settlement.ignored += 1;
                } else {
                    settlement.unlisted += 1;
                }
                continue;
            }
            let (before_sha256, before_unavailable, lines) = match &base.before {
                Before::Hashed { sha256, lines } => (
                    Some(Sha256Digest::from_bytes(*sha256)),
                    None,
                    lines.as_ref().and_then(|lines| {
                        Some(LineCounts {
                            added: 0,
                            removed: u32::try_from(lines.len()).ok()?,
                        })
                    }),
                ),
                unknown => (None, Some(unavailable(unknown)), None),
            };
            changes.push(Change {
                path: path.clone(),
                change: WorkspaceChangeKind::Removed,
                sensitive: base.sensitive,
                before_sha256,
                before_unavailable,
                after_sha256: None,
                lines,
            });
        }
        changes.sort_by(|left, right| {
            left.path
                .cmp(&right.path)
                .then(left.change.cmp(&right.change))
        });
        for change in &mut changes {
            match change.change {
                WorkspaceChangeKind::Added => settlement.added += 1,
                WorkspaceChangeKind::Modified => settlement.modified += 1,
                WorkspaceChangeKind::Removed => settlement.removed += 1,
            }
            if change.sensitive {
                // Privacy exclusion: path and change kind only.
                change.before_sha256 = None;
                change.before_unavailable = None;
                change.after_sha256 = None;
                change.lines = None;
            }
        }
        if changes.len() > limits.rows {
            settlement.unlisted += u32::try_from(changes.len() - limits.rows).unwrap_or(u32::MAX);
            changes.truncate(limits.rows);
            settlement.limits.insert(CoverageLimit::Rows);
        }
        if settlement.unreadable > 0 {
            settlement.limits.insert(CoverageLimit::Unreadable);
        }
        settlement.changes = changes;
        Ok(settlement)
    }
}

/// True when a regular file exists under exactly this spelling, reached only
/// through real directories. On a case-insensitive or normalizing volume an
/// old spelling still resolves after a spelling-only rename, so each
/// component is matched against its directory listing, the way the walk
/// reports names. Each component's type comes from `symlink_metadata`, so a
/// link or junction is never followed; one anywhere on the path, or a
/// directory where the file was, means the file is gone.
fn regular_file_with_spelling(root: &Path, relative: &str) -> bool {
    let mut path = root.to_path_buf();
    let parts = relative.split('/').collect::<Vec<_>>();
    for (index, part) in parts.iter().enumerate() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            return false;
        };
        if !entries
            .flatten()
            .any(|entry| entry.file_name() == std::ffi::OsStr::new(part))
        {
            return false;
        }
        path.push(part);
        let Ok(metadata) = path.symlink_metadata() else {
            return false;
        };
        let kind = metadata.file_type();
        let last = index + 1 == parts.len();
        if kind.is_symlink() || (last && !kind.is_file()) || (!last && !kind.is_dir()) {
            return false;
        }
    }
    true
}

fn unavailable(before: &Before) -> BeforeUnavailable {
    match before {
        Before::Unavailable(reason) => *reason,
        // Settlement stopped the background hasher before this file.
        Before::Pending | Before::Hashed { .. } => BeforeUnavailable::Budget,
    }
}

#[cfg(test)]
mod tests;

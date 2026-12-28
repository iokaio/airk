// SPDX-License-Identifier: Apache-2.0
//! What one source walk observes besides documents: the repositories inside a
//! root, and the files that indexing omits because of their format.
//!
//! A `.git` marker is checked for its form only. Its target is never followed,
//! kept, logged or returned. `source_scope/CONTRACT.md` owns the rules.
use crate::{
    generated_files::{self, SourceFiles, SourceRules},
    policy_ignore::is_alias,
    remembered_folders::RememberedFolders,
    root_identity::RootIdentity,
};
use airk_core::{
    index_catalog::relative_path,
    omitted_files::OmittedFiles,
    repository_boundaries::{
        BoundaryGap, BoundaryGapReason, BoundaryLimit, MAX_BOUNDARY_GAPS, MAX_BOUNDARY_PATH_BYTES,
        MAX_REPOSITORIES, RepositoryBoundary, RepositoryEvidence, SourceBoundaries,
    },
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_MARKER_BYTES: usize = 4096;

/// One source root, as a complete walk observed it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceExamination {
    pub boundaries: SourceBoundaries,
    pub omitted: OmittedFiles,
    #[serde(
        default,
        skip_serializing_if = "airk_core::in_use_files::InUseFiles::is_empty"
    )]
    pub in_use: airk_core::in_use_files::InUseFiles,
    #[serde(
        default,
        skip_serializing_if = "airk_core::skipped_links::SkippedLinks::is_empty"
    )]
    pub skipped_links: airk_core::skipped_links::SkippedLinks,
    /// Generated files that were left out, or that are only suggested. `None` if
    /// there were none, or if the user turned the rule off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_files: Option<airk_core::generated_files::JudgedFiles>,
}

/// What indexing would probably leave out of one root, judged from names. No
/// document is opened, so this can run before the owner approves indexing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourcePreview {
    /// False when a bound ended the walk. `omitted` then covers only the part
    /// that was walked.
    pub complete: bool,
    /// Likely omissions. Only a PDF is certain. Indexing reads every other file
    /// and keeps one that holds text, such as a text file named `notes.doc`.
    pub omitted: OmittedFiles,
    /// Symbolic links and Windows junctions seen in this root during preview.
    pub skipped_links: u64,
    /// Present only for a root that was examined completely.
    pub boundaries: Option<SourceBoundaries>,
}

/// Classify whether a walked filesystem entry is a symbolic link or Windows
/// name-surrogate reparse point (including symlinks, NTFS directory junctions,
/// and WSL/container links, while excluding OneDrive cloud placeholders)
/// without following its target or making any additional system calls.
///
/// - On Windows: uses `FileTypeExt::is_symlink_dir()` and `is_symlink_file()`
///   directly from the directory-entry `FileType`.
/// - On Unix: returns `Some(Other)` iff `file_type.is_symlink()`, never calling
///   `fs::metadata` / `stat`.
pub fn classify_link(
    file_type: &fs::FileType,
) -> Option<airk_core::skipped_links::SkippedLinkKind> {
    use airk_core::skipped_links::SkippedLinkKind;
    if file_type.is_file() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if file_type.is_symlink_dir() {
            Some(SkippedLinkKind::Directory)
        } else if file_type.is_symlink_file() {
            Some(SkippedLinkKind::File)
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        file_type.is_symlink().then_some(SkippedLinkKind::Other)
    }
}

/// Normalize a Windows absolute path (stripping `\\?\` / `\??\` and folding
/// `\\?\UNC\` / `\??\UNC\` to `\\`) into forward-slash form without changing
/// component case. Returns `None` if `raw` is not an absolute Windows path.
fn normalize_windows_absolute(raw: &str) -> Option<String> {
    let stripped = if let Some(rest) = raw
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| raw.strip_prefix(r"\\?\unc\"))
        .or_else(|| raw.strip_prefix(r"\??\UNC\"))
        .or_else(|| raw.strip_prefix(r"\??\unc\"))
    {
        format!("//{}", rest.replace('\\', "/"))
    } else if let Some(rest) = raw
        .strip_prefix(r"\\?\")
        .or_else(|| raw.strip_prefix(r"\??\"))
    {
        let bytes = rest.as_bytes();
        let is_drive = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\';
        let is_volume = rest.starts_with("Volume{");
        if !is_drive && !is_volume {
            return None;
        }
        rest.replace('\\', "/")
    } else if let Some(rest) = raw.strip_prefix(r"\\") {
        if rest.is_empty() || rest.starts_with(['?', '.']) {
            return None;
        }
        format!("//{}", rest.replace('\\', "/"))
    } else {
        let bytes = raw.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
        {
            raw.replace('\\', "/")
        } else {
            return None;
        }
    };
    Some(stripped)
}

/// Resolve a skipped link's target text (`read_link` result, never opening the
/// target) purely in memory against the source root's canonical path, the real
/// directories observed during the walk (`seen_dirs`, containing `""` for root),
/// and the files actually indexed in this root (`indexed_files`).
///
/// Returns `Some(target_rel)` (`""` for the root itself) iff the resolved path
/// stays strictly inside `canonical_root`, every step before `..` and every
/// traversed parent is a real folder in `seen_dirs`, exact component spelling
/// matches without case folding, and the final path is either an indexed file
/// in `indexed_files` or a real folder in `seen_dirs` that contains at least
/// one indexed file. Returns `None` in every case of doubt.
pub(crate) fn resolve_indexed_link_target(
    canonical_root: &Path,
    link_rel: &str,
    raw_target: &Path,
    seen_dirs: &BTreeSet<String>,
    indexed_files: &BTreeSet<String>,
) -> Option<String> {
    resolve_indexed_link_target_with_platform(
        canonical_root.to_str()?,
        link_rel,
        raw_target.to_str()?,
        seen_dirs,
        indexed_files,
        cfg!(windows),
    )
}

fn resolve_indexed_link_target_with_platform(
    canonical_root: &str,
    link_rel: &str,
    raw_target: &str,
    seen_dirs: &BTreeSet<String>,
    indexed_files: &BTreeSet<String>,
    windows: bool,
) -> Option<String> {
    if raw_target.is_empty() || raw_target.contains('\0') {
        return None;
    }
    let must_be_dir = raw_target.ends_with('/') || (windows && raw_target.ends_with('\\'));

    let (mut segments, remainder): (Vec<String>, String) = if windows {
        if let Some(abs_target) = normalize_windows_absolute(raw_target) {
            let abs_root = normalize_windows_absolute(canonical_root)?;
            let root_base = abs_root.trim_end_matches('/');
            let tail = if abs_target == root_base || abs_target.trim_end_matches('/') == root_base {
                ""
            } else {
                abs_target.strip_prefix(root_base)?.strip_prefix('/')?
            };
            (Vec::new(), tail.to_owned())
        } else {
            // Reject root-relative (`\foo`, `/foo`) or drive-relative (`C:foo`) paths.
            if raw_target.starts_with(['\\', '/']) {
                return None;
            }
            let bytes = raw_target.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                return None;
            }
            let parent = match link_rel.rsplit_once('/') {
                Some((dir, _)) => dir.split('/').map(str::to_owned).collect(),
                None => Vec::new(),
            };
            (parent, raw_target.replace('\\', "/"))
        }
    } else if raw_target.starts_with('/') {
        let root_base = canonical_root.trim_end_matches('/');
        let tail = if raw_target == root_base || raw_target.trim_end_matches('/') == root_base {
            ""
        } else if root_base.is_empty() {
            raw_target.trim_start_matches('/')
        } else {
            raw_target.strip_prefix(root_base)?.strip_prefix('/')?
        };
        (Vec::new(), tail.to_owned())
    } else {
        let parent = match link_rel.rsplit_once('/') {
            Some((dir, _)) => dir.split('/').map(str::to_owned).collect(),
            None => Vec::new(),
        };
        (parent, raw_target.to_owned())
    };

    for step in remainder.split('/') {
        if step.is_empty() || step == "." {
            continue;
        }
        if windows && step.contains(':') {
            return None;
        }
        if step == ".." {
            // Rule 2: before each `..`, the path so far must be a real folder
            // that the walk saw.
            let so_far = segments.join("/");
            if !seen_dirs.contains(&so_far) {
                return None;
            }
            segments.pop()?;
            continue;
        }
        // Every parent traversed on the way down must be a real folder seen by
        // the walk (rejects targets behind another symlink or unwalked folder).
        let parent_so_far = segments.join("/");
        if !seen_dirs.contains(&parent_so_far) {
            return None;
        }
        segments.push(step.to_owned());
    }

    let resolved = segments.join("/");
    if relative_path(&resolved, true).is_err() {
        return None;
    }

    if !must_be_dir && !resolved.is_empty() && indexed_files.contains(&resolved) {
        return Some(resolved);
    }
    if seen_dirs.contains(&resolved) {
        let has_indexed = if resolved.is_empty() {
            !indexed_files.is_empty()
        } else {
            let prefix = format!("{resolved}/");
            indexed_files
                .range(prefix.clone()..)
                .next()
                .is_some_and(|path| path.starts_with(&prefix))
        };
        if has_indexed {
            return Some(resolved);
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub struct PreviewLimits {
    pub entries: usize,
    pub duration: Duration,
    /// The largest file that indexing reads.
    pub file_bytes: u64,
    /// The length of what the index puts before the paths of this folder.
    pub path_prefix: usize,
    /// See [`UNDECIDED_BYTES`].
    pub undecided_bytes: usize,
}

/// The names that one preview holds until its walk has ended, because only then
/// it is known whether they are left out as generated. Memory can grow to twice
/// as much.
pub const UNDECIDED_BYTES: usize = 8 * 1024 * 1024;

/// These names, each with whether it is a link. No file name holds a NUL.
struct Undecided {
    names: String,
    limit: usize,
}

impl Undecided {
    /// False if there is no room left.
    fn add(&mut self, link: bool, path: &str) -> bool {
        if self.names.len().saturating_add(path.len() + 2) > self.limit {
            return false;
        }
        self.names.push(if link { 'l' } else { 'f' });
        self.names.push_str(path);
        self.names.push('\0');
        true
    }

    fn each(&self) -> impl Iterator<Item = (bool, &str)> {
        self.names
            .split_terminator('\0')
            .filter_map(|name| Some((name.starts_with('l'), name.get(1..)?)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Absent,
    Repository(RepositoryEvidence),
    Uncertain(BoundaryGapReason),
}

fn probe(directory: &Path, remembered: &RememberedFolders) -> Marker {
    let git = directory.join(".git");
    let metadata = match fs::symlink_metadata(&git) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Marker::Absent,
        Err(_) => return Marker::Uncertain(BoundaryGapReason::MarkerUnreadable),
    };
    if is_alias(&metadata) {
        return Marker::Uncertain(BoundaryGapReason::MarkerAlias);
    }
    if metadata.is_dir() {
        return match fs::symlink_metadata(git.join("HEAD")) {
            Ok(head) if is_alias(&head) => Marker::Uncertain(BoundaryGapReason::MarkerAlias),
            Ok(head) if head.is_file() => Marker::Repository(RepositoryEvidence::GitDirectory),
            Ok(_) => Marker::Uncertain(BoundaryGapReason::MarkerInvalid),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Marker::Uncertain(BoundaryGapReason::MarkerInvalid)
            }
            Err(_) => Marker::Uncertain(BoundaryGapReason::MarkerUnreadable),
        };
    }
    if !metadata.is_file() || metadata.len() > MAX_MARKER_BYTES as u64 {
        return Marker::Uncertain(BoundaryGapReason::MarkerInvalid);
    }
    let marker = {
        let _stage = airk_core::stage_timing::scope("scan.control.repository");
        crate::source_read::read_git_marker(directory, Path::new(".git"), remembered)
    };
    if let Ok(bytes) = &marker {
        crate::read_counts::read(crate::read_counts::Kind::Repository, bytes.len());
    }
    match marker {
        Ok(bytes) if bytes.len() <= MAX_MARKER_BYTES && names_git_directory(&bytes) => {
            Marker::Repository(RepositoryEvidence::GitMarkerFile)
        }
        Ok(_) => Marker::Uncertain(BoundaryGapReason::MarkerInvalid),
        Err(_) => Marker::Uncertain(BoundaryGapReason::MarkerUnreadable),
    }
}

/// One line: `gitdir: `, a path, and at most one LF or CRLF.
fn names_git_directory(bytes: &[u8]) -> bool {
    let Some(line) = bytes.strip_prefix(b"gitdir: ") else {
        return false;
    };
    let target = match line.strip_suffix(b"\n") {
        Some(line) => line.strip_suffix(b"\r").unwrap_or(line),
        None => line,
    };
    target.iter().any(|byte| *byte != b' ') && !target.iter().any(u8::is_ascii_control)
}

#[derive(Clone, Copy)]
struct Limits {
    repositories: usize,
    gaps: usize,
    path_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            repositories: MAX_REPOSITORIES,
            gaps: MAX_BOUNDARY_GAPS,
            path_bytes: MAX_BOUNDARY_PATH_BYTES,
        }
    }
}

/// Collects one root's boundaries while the walk runs. A directory appears as a
/// repository or as a gap, never as both.
pub(crate) struct Examiner {
    root: PathBuf,
    /// Absent for a walk that keeps no roster. It then reads no marker file.
    probe: Option<fn(&Path, &RememberedFolders) -> Marker>,
    remembered: RememberedFolders,
    limits: Limits,
    repositories: BTreeMap<String, RepositoryEvidence>,
    gaps: BTreeMap<String, BoundaryGapReason>,
    path_bytes: usize,
    unlocalized: Option<BoundaryLimit>,
    withheld: Vec<String>,
    unnamed_withheld: usize,
}

pub(crate) type SharedExaminer = Arc<Mutex<Examiner>>;

impl Examiner {
    pub(crate) fn new(root: &Path) -> Self {
        Self::with_limits(root, Limits::default())
    }

    pub(crate) fn shared(root: &Path) -> SharedExaminer {
        Arc::new(Mutex::new(Self::new(root)))
    }

    /// For a walk that only reports the branches it leaves out.
    pub(crate) fn branches(root: &Path) -> SharedExaminer {
        Arc::new(Mutex::new(Self {
            probe: None,
            ..Self::new(root)
        }))
    }

    fn with_limits(root: &Path, limits: Limits) -> Self {
        Self {
            root: root.to_path_buf(),
            probe: Some(probe),
            remembered: RememberedFolders::none(),
            limits,
            repositories: BTreeMap::new(),
            gaps: BTreeMap::new(),
            path_bytes: 0,
            unlocalized: None,
            withheld: Vec::new(),
            unnamed_withheld: 0,
        }
    }

    /// The folders whose markers this walk must not read.
    pub(crate) fn remember(&mut self, folders: &RememberedFolders) {
        self.remembered = folders.clone();
    }

    /// Probe one admitted directory.
    pub(crate) fn directory(&mut self, directory: &Path) {
        // One reached bound already makes every repository here uncertain.
        let Some(probe) = self.probe.filter(|_| self.unlocalized.is_none()) else {
            return;
        };
        let marker = probe(directory, &self.remembered);
        if marker == Marker::Absent {
            return;
        }
        let (path, exact) = self.locate(directory);
        match marker {
            Marker::Repository(evidence) if exact => {
                if !self.gaps.contains_key(&path)
                    && self.admits(
                        &path,
                        self.repositories.len() < self.limits.repositories,
                        BoundaryLimit::Repositories,
                    )
                {
                    self.repositories.insert(path, evidence);
                }
            }
            Marker::Uncertain(reason) if exact => self.gap(path, reason),
            // No portable path names this directory, so its nearest nameable
            // ancestor holds the uncertainty.
            _ => self.gap(path, BoundaryGapReason::MarkerUnreadable),
        }
    }

    /// Record a branch that the walk leaves out because its own ignore rules
    /// cannot be established.
    pub(crate) fn withhold(&mut self, directory: &Path) {
        let (path, _) = self.locate(directory);
        if self.withheld.last() == Some(&path) {
            return;
        }
        if self.withheld.len() < MAX_BOUNDARY_GAPS {
            self.withheld.push(path.clone());
        } else {
            self.unnamed_withheld += 1;
        }
        self.gap(path, BoundaryGapReason::IgnoreRulesUnavailable);
    }

    fn gap(&mut self, path: String, reason: BoundaryGapReason) {
        if self.unlocalized.is_some() || self.gaps.contains_key(&path) {
            return;
        }
        if self.admits(
            &path,
            self.gaps.len() < self.limits.gaps,
            BoundaryLimit::Gaps,
        ) {
            self.repositories.remove(&path);
            self.gaps.insert(path, reason);
        }
    }

    fn admits(&mut self, path: &str, room: bool, limit: BoundaryLimit) -> bool {
        if !room {
            self.unlocalized = Some(limit);
        } else if self.path_bytes + path.len() > self.limits.path_bytes {
            self.unlocalized = Some(BoundaryLimit::Bytes);
        } else {
            self.path_bytes += path.len();
        }
        self.unlocalized.is_none()
    }

    /// The root-relative path, or the nearest ancestor that has one.
    fn locate(&self, directory: &Path) -> (String, bool) {
        for (steps, candidate) in directory.ancestors().enumerate() {
            let Ok(relative) = candidate.strip_prefix(&self.root) else {
                break;
            };
            let parts: Option<Vec<&str>> = relative
                .components()
                .map(|part| match part {
                    Component::Normal(name) => name.to_str(),
                    _ => None,
                })
                .collect();
            if let Some(path) = parts.map(|parts| parts.join("/"))
                && relative_path(&path, true).is_ok()
            {
                return (path, steps == 0);
            }
        }
        (String::new(), false)
    }

    /// Branches left out, and how many more the bound does not name.
    pub(crate) fn take_withheld(&mut self) -> (Vec<String>, usize) {
        (
            std::mem::take(&mut self.withheld),
            std::mem::take(&mut self.unnamed_withheld),
        )
    }

    pub(crate) fn take_boundaries(&mut self) -> SourceBoundaries {
        SourceBoundaries {
            repositories: std::mem::take(&mut self.repositories)
                .into_iter()
                .map(|(path, evidence)| RepositoryBoundary { path, evidence })
                .collect(),
            gaps: std::mem::take(&mut self.gaps)
                .into_iter()
                .map(|(path, reason)| BoundaryGap { path, reason })
                .collect(),
            unlocalized: self.unlocalized.take(),
        }
    }
}

pub(crate) fn lock(examiner: &SharedExaminer) -> std::sync::MutexGuard<'_, Examiner> {
    examiner
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Walk one root with the scan's own admission rules, without opening a
/// document. It fails where a scan's discovery would fail. The names of binary
/// document formats show what indexing will probably omit. Any other binary file
/// is known only once a scan has read it. As in a scan, files that a complete walk
/// leaves out as generated are not counted. A walk that a limit ends counts only
/// what no judgment can leave out, so the folder holds at least that.
pub fn preview(
    root: &Path,
    data_dir: &Path,
    source_rules: SourceRules<'_>,
    limits: PreviewLimits,
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<SourcePreview> {
    look(root, data_dir, source_rules, limits, checkpoint, false)
}

/// [`preview`] of a folder that was reviewed under its canonical path `root`.
/// It refuses the folder unless `root` still resolves to itself, under the
/// spelling rule of registered roots, and the folder keeps the same native
/// identity from before the walk to after it. A redirected or replaced folder
/// therefore never lends its count to the reviewed one.
pub fn preview_exact(
    root: &Path,
    data_dir: &Path,
    source_rules: SourceRules<'_>,
    limits: PreviewLimits,
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<SourcePreview> {
    look(root, data_dir, source_rules, limits, checkpoint, true)
}

/// Windows may add a verbatim prefix to either spelling; it names the same path.
pub(crate) fn same_spelling(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a == b
            || a.to_str().zip(b.to_str()).is_some_and(|(a, b)| {
                a.strip_prefix(r"\\?\").unwrap_or(a) == b.strip_prefix(r"\\?\").unwrap_or(b)
            })
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

pub(crate) fn identity(root: &Path, reviewed: &Path) -> Result<RootIdentity> {
    let identity = RootIdentity::of(root).context("read the source root identity")?;
    ensure!(
        same_spelling(Path::new(&identity.path), reviewed),
        "source root no longer resolves to its reviewed path"
    );
    Ok(identity)
}

fn look(
    reviewed: &Path,
    data_dir: &Path,
    source_rules: SourceRules<'_>,
    limits: PreviewLimits,
    checkpoint: &dyn Fn() -> Result<()>,
    exact: bool,
) -> Result<SourcePreview> {
    checkpoint()?;
    if let Some(policy) = source_rules.policy {
        policy.validate()?;
    }
    let root = reviewed.canonicalize().context("resolve source root")?;
    let before = if exact {
        ensure!(
            same_spelling(&root, reviewed),
            "source root no longer resolves to its reviewed path"
        );
        Some(identity(&root, reviewed)?)
    } else {
        None
    };
    let seen = walk(&root, data_dir, source_rules, limits, checkpoint)?;
    if let Some(before) = before {
        ensure!(
            before.same(&identity(&root, reviewed)?),
            "source root changed during the walk"
        );
    }
    Ok(seen)
}

fn walk(
    root: &Path,
    data_dir: &Path,
    source_rules: SourceRules<'_>,
    limits: PreviewLimits,
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<SourcePreview> {
    let root = root.to_path_buf();
    crate::source_scope::require_source_root(&root)?;
    ensure!(root.is_dir(), "source root is not a directory");
    // Before the folder is approved, its index directory need not exist yet.
    let data_dir = match data_dir.canonicalize() {
        Err(error) if error.kind() == ErrorKind::NotFound => data_dir.to_path_buf(),
        resolved => resolved.context("resolve index directory")?,
    };
    let started = Instant::now();
    let examiner = Examiner::shared(&root);
    let mut result = SourcePreview {
        complete: true,
        ..Default::default()
    };
    let remembered = source_rules.remembered();
    let walk = crate::discovery_selected_with_controls(
        &root,
        &data_dir,
        None,
        source_rules.policy.cloned(),
        &remembered,
        None,
        Some(examiner.clone()),
    );
    let setting = source_rules.setting();
    let mut files = if setting.is_on() {
        let kept = generated_files::kept_in(&setting, source_rules.policy, &root)?;
        Some(SourceFiles::new(kept))
    } else {
        None
    };
    let mut undecided = Undecided {
        names: String::new(),
        limit: limits.undecided_bytes,
    };
    let mut entries = 0;
    for entry in walk {
        checkpoint()?;
        if entries >= limits.entries || started.elapsed() >= limits.duration {
            result.complete = false;
            return Ok(result);
        }
        entries += 1;
        let entry = entry.context("source discovery failed")?;
        let Some(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_file() {
            if entry.depth() > 0 && classify_link(&kind).is_some() {
                let path = entry.path().strip_prefix(&root)?.to_string_lossy();
                let path = path.replace('\\', "/");
                if files.as_ref().is_none_or(|files| !files.in_packages(&path)) {
                    result.skipped_links = result.skipped_links.saturating_add(1);
                } else if !undecided.add(true, &path) {
                    result.complete = false;
                    return Ok(result);
                }
            }
            continue;
        }
        let path = entry
            .path()
            .strip_prefix(&root)?
            .to_str()
            .context("non-UTF-8 source path is unsupported")?
            .replace('\\', "/");
        if let Some(files) = &mut files {
            files.see(&path);
            // The scan itself reports a file that is gone by now.
            if let Ok(metadata) = entry.metadata()
                && generated_files::indexing_could_take(
                    &path,
                    limits.path_prefix,
                    metadata.len(),
                    limits.file_bytes,
                )
            {
                files.add(&path, metadata.len());
            }
        }
        if path.len() + limits.path_prefix > 4096 || !crate::documents::omitted_by_name(&path) {
            continue;
        }
        if files.as_ref().is_none_or(|files| !files.undecided(&path)) {
            result.omitted.record(&path);
        } else if !undecided.add(false, &path) {
            result.complete = false;
            return Ok(result);
        }
    }
    checkpoint()?;
    let judged = files.map(SourceFiles::judge).unwrap_or_default();
    for (link, path) in undecided.each() {
        checkpoint()?;
        if link {
            let counts = !judged.leaves_out_all_beside(path);
            result.skipped_links = result.skipped_links.saturating_add(u64::from(counts));
        } else if !judged.leaves_out(path) {
            result.omitted.record(path);
        }
    }
    // A root that the policy excludes completely yields no entry at all.
    if entries > 0 {
        result.boundaries = Some(lock(&examiner).take_boundaries());
    }
    Ok(result)
}

#[cfg(test)]
mod link_resolution_tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn resolves_relative_absolute_and_parent_paths_strictly_in_memory() {
        let dirs = set(&["", "docs", "docs/sub", "empty", "src"]);
        let files = set(&["AGENTS.md", "docs/guide.md", "docs/sub/a.md", "src/lib.rs"]);

        // Relative file & folder links (Unix and Windows).
        for win in [false, true] {
            let root = if win {
                r"\\?\C:\Work\Repo"
            } else {
                "/work/repo"
            };
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "CLAUDE.md",
                    "AGENTS.md",
                    &dirs,
                    &files,
                    win
                ),
                Some("AGENTS.md".into())
            );
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "docs/sub/up",
                    "../../AGENTS.md",
                    &dirs,
                    &files,
                    win
                ),
                Some("AGENTS.md".into())
            );
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "docs/link_src",
                    "../src",
                    &dirs,
                    &files,
                    win
                ),
                Some("src".into())
            );
            // Trailing slash on a file is rejected; on a directory is accepted.
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "bad_slash",
                    "AGENTS.md/",
                    &dirs,
                    &files,
                    win
                ),
                None
            );
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "dir_slash",
                    "docs/",
                    &dirs,
                    &files,
                    win
                ),
                Some("docs".into())
            );
            // Empty directory has no indexed file -> rejected.
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root, "to_empty", "empty", &dirs, &files, win
                ),
                None
            );
            // Different upper/lower case -> rejected (doubt stays in gap).
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "CLAUDE.md",
                    "agents.md",
                    &dirs,
                    &files,
                    win
                ),
                None
            );
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "docs/case",
                    "../SRC/lib.rs",
                    &dirs,
                    &files,
                    win
                ),
                None
            );
            // `..` through a symlink or unwalked dir -> rejected!
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "docs/sneaky",
                    "link_dir/../guide.md",
                    &dirs,
                    &files,
                    win
                ),
                None
            );
            // Target behind another link -> rejected!
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "chain",
                    "link_dir/guide.md",
                    &dirs,
                    &files,
                    win
                ),
                None
            );
            // Climbing above root (even back in) -> rejected!
            assert_eq!(
                resolve_indexed_link_target_with_platform(
                    root,
                    "docs/escape",
                    "../../repo/AGENTS.md",
                    &dirs,
                    &files,
                    win
                ),
                None
            );
        }

        // Windows junction prefixes (\??\, \\?\, plain drive, UNC) & sibling prefix rejection.
        assert_eq!(
            resolve_indexed_link_target_with_platform(
                r"\\?\C:\Work\Repo",
                "junc",
                r"\??\C:\Work\Repo\docs",
                &dirs,
                &files,
                true
            ),
            Some("docs".into())
        );
        assert_eq!(
            resolve_indexed_link_target_with_platform(
                r"\\?\C:\Work\Repo",
                "junc2",
                r"C:\Work\Repo\src\lib.rs",
                &dirs,
                &files,
                true
            ),
            Some("src/lib.rs".into())
        );
        // Sibling directory with same prefix (`Repo2`) must NOT match `Repo`.
        assert_eq!(
            resolve_indexed_link_target_with_platform(
                r"\\?\C:\Work\Repo",
                "sibling",
                r"\??\C:\Work\Repo2\docs",
                &dirs,
                &files,
                true
            ),
            None
        );
        // Case difference in Windows absolute root -> rejected.
        assert_eq!(
            resolve_indexed_link_target_with_platform(
                r"\\?\C:\Work\Repo",
                "case_abs",
                r"\??\c:\work\repo\docs",
                &dirs,
                &files,
                true
            ),
            None
        );
        // UNC canonical root & junction target.
        assert_eq!(
            resolve_indexed_link_target_with_platform(
                r"\\?\UNC\srv\share\Repo",
                "unc_junc",
                r"\??\UNC\srv\share\Repo\docs",
                &dirs,
                &files,
                true
            ),
            Some("docs".into())
        );
        // Unix absolute inside vs sibling outside.
        assert_eq!(
            resolve_indexed_link_target_with_platform(
                "/work/repo",
                "abs_ok",
                "/work/repo/docs/guide.md",
                &dirs,
                &files,
                false
            ),
            Some("docs/guide.md".into())
        );
        assert_eq!(
            resolve_indexed_link_target_with_platform(
                "/work/repo",
                "abs_sib",
                "/work/repo2/docs/guide.md",
                &dirs,
                &files,
                false
            ),
            None
        );
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: Apache-2.0
//! What one source walk observes besides documents: the repositories inside a
//! root, and the files that indexing omits because of their format.
//!
//! A `.git` marker is checked for its form only. Its target is never followed,
//! kept, logged or returned. `source_scope/CONTRACT.md` owns the rules.
use crate::{policy_ignore::is_alias, root_identity::RootIdentity};
use airk_core::{
    index_catalog::relative_path,
    omitted_files::OmittedFiles,
    repository_boundaries::{
        BoundaryGap, BoundaryGapReason, BoundaryLimit, MAX_BOUNDARY_GAPS, MAX_BOUNDARY_PATH_BYTES,
        MAX_REPOSITORIES, RepositoryBoundary, RepositoryEvidence, SourceBoundaries,
    },
    source_policy::SourcePolicy,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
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
    /// Present only for a root that was examined completely.
    pub boundaries: Option<SourceBoundaries>,
}

#[derive(Clone, Copy, Debug)]
pub struct PreviewLimits {
    pub entries: usize,
    pub duration: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Absent,
    Repository(RepositoryEvidence),
    Uncertain(BoundaryGapReason),
}

fn probe(directory: &Path) -> Marker {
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
        crate::source_read::read_git_marker(directory, Path::new(".git"))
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
    probe: Option<fn(&Path) -> Marker>,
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
            limits,
            repositories: BTreeMap::new(),
            gaps: BTreeMap::new(),
            path_bytes: 0,
            unlocalized: None,
            withheld: Vec::new(),
            unnamed_withheld: 0,
        }
    }

    /// Probe one admitted directory.
    pub(crate) fn directory(&mut self, directory: &Path) {
        // One reached bound already makes every repository here uncertain.
        let Some(probe) = self.probe.filter(|_| self.unlocalized.is_none()) else {
            return;
        };
        let marker = probe(directory);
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
/// is known only once a scan has read it.
pub fn preview(
    root: &Path,
    data_dir: &Path,
    source_policy: Option<&SourcePolicy>,
    limits: PreviewLimits,
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<SourcePreview> {
    look(root, data_dir, source_policy, limits, checkpoint, false)
}

/// [`preview`] of a folder that was reviewed under its canonical path `root`.
/// It refuses the folder unless `root` still resolves to itself, under the
/// spelling rule of registered roots, and the folder keeps the same native
/// identity from before the walk to after it. A redirected or replaced folder
/// therefore never lends its count to the reviewed one.
pub fn preview_exact(
    root: &Path,
    data_dir: &Path,
    source_policy: Option<&SourcePolicy>,
    limits: PreviewLimits,
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<SourcePreview> {
    look(root, data_dir, source_policy, limits, checkpoint, true)
}

/// Windows may add a verbatim prefix to either spelling; it names the same path.
fn same_spelling(a: &Path, b: &Path) -> bool {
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

fn identity(root: &Path, reviewed: &Path) -> Result<RootIdentity> {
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
    source_policy: Option<&SourcePolicy>,
    limits: PreviewLimits,
    checkpoint: &dyn Fn() -> Result<()>,
    exact: bool,
) -> Result<SourcePreview> {
    checkpoint()?;
    if let Some(policy) = source_policy {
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
    let seen = walk(&root, data_dir, source_policy, limits, checkpoint)?;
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
    source_policy: Option<&SourcePolicy>,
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
    let walk = crate::discovery_selected_with_controls(
        &root,
        &data_dir,
        None,
        source_policy.cloned(),
        None,
        Some(examiner.clone()),
    );
    let mut entries = 0;
    for entry in walk {
        checkpoint()?;
        if entries >= limits.entries || started.elapsed() >= limits.duration {
            result.complete = false;
            return Ok(result);
        }
        entries += 1;
        let entry = entry.context("source discovery failed")?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry
            .path()
            .strip_prefix(&root)?
            .to_str()
            .context("non-UTF-8 source path is unsupported")?
            .replace('\\', "/");
        if path.len() <= 4096 && crate::documents::omitted_by_name(&path) {
            result.omitted.record(&path);
        }
    }
    // A root that the policy excludes completely yields no entry at all.
    if entries > 0 {
        result.boundaries = Some(lock(&examiner).take_boundaries());
    }
    Ok(result)
}

#[cfg(test)]
mod tests;

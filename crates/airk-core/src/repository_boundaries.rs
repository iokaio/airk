// SPDX-License-Identifier: Apache-2.0
//! Repository boundaries that indexing observed inside one source root.
//!
//! A boundary is an indexed directory holding a Git directory or a valid marker
//! file. The marker's target is never followed, kept or reported. A root with
//! no [`SourceBoundaries`] has not been examined, which differs from a root
//! examined and found to hold no repository.
use crate::index_catalog::relative_path;
use anyhow::ensure;
use serde::{Deserialize, Serialize};

/// Per source root.
pub const MAX_REPOSITORIES: usize = 4_096;
pub const MAX_BOUNDARY_GAPS: usize = 256;
/// The paths of all rows together.
pub const MAX_BOUNDARY_PATH_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryEvidence {
    GitDirectory,
    /// A `.git` file, as worktrees and submodules use.
    GitMarkerFile,
}

/// `path` is relative to the source root, and `""` is the root itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryBoundary {
    pub path: String,
    pub evidence: RepositoryEvidence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryGapReason {
    /// The marker is present but does not have a valid form.
    MarkerInvalid,
    MarkerUnreadable,
    /// The marker is a link or other alias, which is never followed.
    MarkerAlias,
    DirectoryUnreadable,
    /// The branch's own ignore rules could not be established, so it was withheld.
    IgnoreRulesUnavailable,
}

/// Nothing at or below `path` has a certain nearest repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundaryGap {
    pub path: String,
    pub reason: BoundaryGapReason,
}

/// Which bound ended discovery without saying where it stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryLimit {
    Repositories,
    Gaps,
    Bytes,
}

/// One examined root. Both lists ascend by path with no repeats, and no path is
/// in both. While `unlocalized` is set, no repository in this root is certain. A
/// gap makes only its own branch uncertain.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct SourceBoundaries {
    pub repositories: Vec<RepositoryBoundary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<BoundaryGap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unlocalized: Option<BoundaryLimit>,
}

impl SourceBoundaries {
    /// Every rule above, over the whole roster. Decoding applies it, and a writer
    /// applies it before it stores a roster.
    pub fn validate(&self) -> anyhow::Result<()> {
        let repositories = self.repositories.iter().map(|row| row.path.as_str());
        let gaps = self.gaps.iter().map(|row| row.path.as_str());
        ascending(repositories.clone(), MAX_REPOSITORIES)?;
        ascending(gaps.clone(), MAX_BOUNDARY_GAPS)?;
        ensure!(
            self.gaps.iter().all(|gap| self
                .repositories
                .binary_search_by(|row| row.path.cmp(&gap.path))
                .is_err()),
            "one path is both a repository and a gap"
        );
        ensure!(
            repositories.chain(gaps).map(str::len).sum::<usize>() <= MAX_BOUNDARY_PATH_BYTES,
            "too many repository boundary path bytes"
        );
        Ok(())
    }
}

/// The wire form before its rows are compared with each other.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unchecked {
    repositories: Vec<RepositoryBoundary>,
    #[serde(default)]
    gaps: Vec<BoundaryGap>,
    #[serde(default, deserialize_with = "crate::read_arguments::present_value")]
    unlocalized: Option<BoundaryLimit>,
}

impl TryFrom<Unchecked> for SourceBoundaries {
    type Error = anyhow::Error;

    fn try_from(rows: Unchecked) -> anyhow::Result<Self> {
        let checked = Self {
            repositories: rows.repositories,
            gaps: rows.gaps,
            unlocalized: rows.unlocalized,
        };
        checked.validate()?;
        Ok(checked)
    }
}

fn ascending<'a>(paths: impl Iterator<Item = &'a str>, maximum: usize) -> anyhow::Result<()> {
    let mut previous: Option<&str> = None;
    for (position, path) in paths.enumerate() {
        ensure!(position < maximum, "too many repository boundary rows");
        relative_path(path, true)?;
        ensure!(
            previous.is_none_or(|earlier| earlier < path),
            "repository boundary rows must ascend by path"
        );
        previous = Some(path);
    }
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! Repository boundaries that indexing observed inside one source root.
//!
//! A boundary is an indexed directory holding a Git directory or a valid marker
//! file. The marker's target is never followed, kept or reported. A root with
//! no [`SourceBoundaries`] has not been examined, which differs from a root
//! examined and found to hold no repository.
use crate::index_catalog::relative_path;
use anyhow::ensure;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

/// Per source root.
pub const MAX_REPOSITORIES: usize = 4_096;
pub const MAX_BOUNDARY_GAPS: usize = 256;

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

/// One examined root. Both lists ascend by path with no repeats. While
/// `unlocalized` is set, no repository in this root is certain. A gap makes only
/// its own branch uncertain.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceBoundaries {
    #[serde(deserialize_with = "repositories")]
    pub repositories: Vec<RepositoryBoundary>,
    #[serde(
        default,
        deserialize_with = "gaps",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub gaps: Vec<BoundaryGap>,
    #[serde(
        default,
        deserialize_with = "crate::verification::present_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub unlocalized: Option<BoundaryLimit>,
}

fn repositories<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<RepositoryBoundary>, D::Error> {
    let rows = Vec::<RepositoryBoundary>::deserialize(deserializer)?;
    ascending(rows.iter().map(|row| row.path.as_str()), MAX_REPOSITORIES)
        .map_err(D::Error::custom)?;
    Ok(rows)
}

fn gaps<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<BoundaryGap>, D::Error> {
    let rows = Vec::<BoundaryGap>::deserialize(deserializer)?;
    ascending(rows.iter().map(|row| row.path.as_str()), MAX_BOUNDARY_GAPS)
        .map_err(D::Error::custom)?;
    Ok(rows)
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

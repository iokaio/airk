// SPDX-License-Identifier: Apache-2.0
//! Which folders to leave out of an index that is over a size limit (Decision
//! 194). This is a pure choice over measured sizes. The review of a new folder
//! and an indexing run use the same one.
mod choice;
mod tree;
use anyhow::{Result, ensure};
pub use choice::{Room, choose};
use serde::{Deserialize, Serialize};
pub use tree::{FileKind, FolderCount, FolderTree};

/// What indexing counts against its limits. `extracted_bytes` is absent where
/// the text was not extracted, and that limit is then not judged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndexedSize {
    pub source_bytes: u64,
    pub files: u64,
    pub extracted_bytes: Option<u64>,
}

/// One of the three limits on the size of an index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SizeLimit {
    SourceBytes,
    ExtractedBytes,
    Files,
}

impl SizeLimit {
    pub const ALL: [Self; 3] = [Self::SourceBytes, Self::ExtractedBytes, Self::Files];
}

/// The largest size that an index may have. A size equal to it still fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllowedSize {
    pub source_bytes: u64,
    pub files: u64,
    pub extracted_bytes: u64,
}

impl AllowedSize {
    pub fn of(&self, limit: SizeLimit) -> u64 {
        match limit {
            SizeLimit::SourceBytes => self.source_bytes,
            SizeLimit::ExtractedBytes => self.extracted_bytes,
            SizeLimit::Files => self.files,
        }
    }

    /// The limits that `size` is over, in the order of [`SizeLimit::ALL`].
    pub fn exceeded(&self, size: &IndexedSize) -> Vec<SizeLimit> {
        SizeLimit::ALL
            .into_iter()
            .filter(|limit| size.of(*limit).is_some_and(|size| size > self.of(*limit)))
            .collect()
    }
}

impl IndexedSize {
    pub fn of(&self, limit: SizeLimit) -> Option<u64> {
        match limit {
            SizeLimit::SourceBytes => Some(self.source_bytes),
            SizeLimit::ExtractedBytes => self.extracted_bytes,
            SizeLimit::Files => Some(self.files),
        }
    }

    /// Both sizes together. The extracted size stays known only if both are.
    pub fn plus(self, other: Self) -> Self {
        Self {
            source_bytes: self.source_bytes.saturating_add(other.source_bytes),
            files: self.files.saturating_add(other.files),
            extracted_bytes: self
                .extracted_bytes
                .zip(other.extracted_bytes)
                .map(|(a, b)| a.saturating_add(b)),
        }
    }

    pub fn minus(self, other: Self) -> Self {
        Self {
            source_bytes: self.source_bytes.saturating_sub(other.source_bytes),
            files: self.files.saturating_sub(other.files),
            extracted_bytes: self
                .extracted_bytes
                .zip(other.extracted_bytes)
                .map(|(a, b)| a.saturating_sub(b)),
        }
    }
}

/// A folder with what it adds to the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderSize {
    /// The canonical path of its source folder.
    pub source: String,
    /// Its path below that source folder.
    pub path: String,
    pub size: IndexedSize,
}

/// A folder to leave out, and the limit that it was chosen for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenFolder {
    pub limit: SizeLimit,
    pub folder: FolderSize,
}

/// Why AIRK left a folder out by itself: the limit that the whole
/// index was over, and what the folder held when it was measured. It is part of
/// the stored exclusion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeExclusion {
    pub limit: SizeLimit,
    pub allowed: u64,
    /// The size of the whole index against `limit`.
    pub measured: u64,
    /// The size of the folder. It can be 0 if the limit counts files.
    pub source_bytes: u64,
    pub files: u64,
    /// Present exactly if the limit counts extracted text. Only then is the
    /// text extracted to measure it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extracted_bytes: Option<u64>,
}

impl SizeExclusion {
    /// The record for `chosen` in an index of size `total`.
    pub fn of(chosen: &ChosenFolder, total: &IndexedSize, allowed: &AllowedSize) -> Self {
        let size = chosen.folder.size;
        Self {
            limit: chosen.limit,
            allowed: allowed.of(chosen.limit),
            measured: total.of(chosen.limit).unwrap_or(0),
            source_bytes: size.source_bytes,
            files: size.files,
            extracted_bytes: size
                .extracted_bytes
                .filter(|_| chosen.limit == SizeLimit::ExtractedBytes),
        }
    }

    pub fn validate(&self) -> Result<()> {
        let counted = match self.limit {
            SizeLimit::SourceBytes => self.source_bytes,
            SizeLimit::ExtractedBytes => self.extracted_bytes.unwrap_or(0),
            SizeLimit::Files => self.files,
        };
        ensure!(
            self.allowed > 0
                && self.measured > self.allowed
                && self.files > 0
                && counted > 0
                && self.extracted_bytes.is_some() == (self.limit == SizeLimit::ExtractedBytes),
            "invalid size of an automatic exclusion"
        );
        Ok(())
    }
}

/// The most folders that AIRK leaves out of one index at once.
pub const MAX_OVERSIZED_FOLDERS: usize = 64;

/// One folder that a failed scan would have to leave out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OversizedFolder {
    /// The canonical path of its source folder.
    pub source: String,
    pub path: String,
    pub size: SizeExclusion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SizeChoice {
    /// The index is within every limit that was measured.
    Fits,
    /// Without these folders it is. They come in the order in which they were
    /// chosen.
    LeaveOut(Vec<ChosenFolder>),
    /// No choice of the allowed number of folders brings it within this limit.
    NotEnough(SizeLimit),
}

/// The most folders that one list of a [`SizeCheck`] names.
pub const MAX_LARGEST: usize = 8;

/// Source files and their bytes. The extracted text is known only once files
/// are indexed, so a review never states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSize {
    pub source_bytes: u64,
    pub files: u64,
}

impl From<IndexedSize> for SourceSize {
    fn from(size: IndexedSize) -> Self {
        Self {
            source_bytes: size.source_bytes,
            files: size.files,
        }
    }
}

/// One subfolder of a folder under review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredFolder {
    /// The canonical path of its source folder, as in the draft.
    pub source: String,
    pub path: String,
    pub source_bytes: u64,
    pub files: u64,
}

impl From<&FolderSize> for MeasuredFolder {
    fn from(folder: &FolderSize) -> Self {
        Self {
            source: folder.source.clone(),
            path: folder.path.clone(),
            source_bytes: folder.size.source_bytes,
            files: folder.size.files,
        }
    }
}

/// Whether a folder under review is within the limits on source bytes and
/// files. The limit on extracted text is checked only while indexing, so no
/// state promises that indexing will succeed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum SizeCheck {
    /// `measured` is the most that the folder can hold.
    Fits {
        limits: SourceSize,
        measured: SourceSize,
    },
    Over {
        limits: SourceSize,
        measured: SourceSize,
        /// The folders to leave out, at any level and none in another. Empty when
        /// no choice that the new folder can still exclude is enough.
        suggested: Vec<MeasuredFolder>,
        /// Without `suggested` the rest is within the limits.
        fits_after: bool,
        /// The largest first-level folders, `suggested` or not.
        largest: Vec<MeasuredFolder>,
    },
    /// The measurement ended early, so nothing says whether the folder fits.
    Incomplete {
        limits: SourceSize,
        /// Upper bounds, if every file was counted but not every file could be
        /// opened to see whether it is text. Absent if files were not counted.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        measured: Option<SourceSize>,
        /// With the same upper bounds. Nothing here is a suggestion.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        largest: Vec<MeasuredFolder>,
    },
    /// The folder could not be measured.
    Unavailable {},
}

impl SizeCheck {
    /// The answer for sizes that decide whether the folder fits. It suggests
    /// only what `room` still takes. `checkpoint` ends it with its error.
    pub fn decided(
        tree: &FolderTree,
        allowed: &AllowedSize,
        room: Room<'_>,
        checkpoint: &dyn Fn() -> Result<()>,
    ) -> Result<Self> {
        let (limits, measured) = (limits(allowed), tree.total().into());
        let suggested = match choose(tree, allowed, room, checkpoint)? {
            SizeChoice::Fits => return Ok(Self::Fits { limits, measured }),
            SizeChoice::LeaveOut(folders) => folders,
            SizeChoice::NotEnough(_) => vec![],
        };
        Ok(Self::Over {
            limits,
            measured,
            fits_after: !suggested.is_empty(),
            suggested: suggested
                .iter()
                .map(|chosen| MeasuredFolder::from(&chosen.folder))
                .collect(),
            largest: largest(tree, allowed),
        })
    }

    /// The answer for upper bounds that are over a limit.
    pub fn bounded(tree: &FolderTree, allowed: &AllowedSize) -> Self {
        Self::Incomplete {
            limits: limits(allowed),
            measured: Some(tree.total().into()),
            largest: largest(tree, allowed),
        }
    }

    /// The answer when not even every name was seen.
    pub fn unfinished(allowed: &AllowedSize) -> Self {
        Self::Incomplete {
            limits: limits(allowed),
            measured: None,
            largest: vec![],
        }
    }
}

fn limits(allowed: &AllowedSize) -> SourceSize {
    SourceSize {
        source_bytes: allowed.source_bytes,
        files: allowed.files,
    }
}

/// The largest first-level folders by the first limit that is exceeded.
fn largest(tree: &FolderTree, allowed: &AllowedSize) -> Vec<MeasuredFolder> {
    let limit = allowed
        .exceeded(&tree.total())
        .first()
        .copied()
        .unwrap_or(SizeLimit::SourceBytes);
    let mut folders = tree.first_level();
    folders.sort_by(|a, b| {
        b.size
            .of(limit)
            .cmp(&a.size.of(limit))
            .then_with(|| (&a.source, &a.path).cmp(&(&b.source, &b.path)))
    });
    folders
        .iter()
        .take(MAX_LARGEST)
        .map(MeasuredFolder::from)
        .collect()
}

#[cfg(test)]
mod tests;

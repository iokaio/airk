// SPDX-License-Identifier: Apache-2.0
//! What indexing leaves out, in the short form that replies carry. The complete
//! record per source root is [`OmittedFiles`] and [`SourceBoundaries`].
use crate::{
    omitted_files::{OmittedFiles, OmittedFormat},
    repository_boundaries::{BoundaryGapReason, SourceBoundaries},
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BTreeMap};

pub const MAX_FORMATS: usize = 8;
/// Example paths for each listed format.
pub const MAX_EXAMPLES: usize = 3;
pub const MAX_WITHHELD_FOLDERS: usize = 8;
/// All paths in one value together.
pub const MAX_PATH_BYTES: usize = 2048;

/// One source root of the index, as its last complete scan observed it. `alias`
/// is empty for the primary root.
#[derive(Clone, Copy, Debug)]
pub struct ExaminedRoot<'a> {
    pub alias: &'a str,
    pub boundaries: &'a SourceBoundaries,
    pub omitted: &'a OmittedFiles,
}

/// What one index leaves out. Paths are spelled as the index spells them, with
/// `.` for the primary root itself.
///
/// `files` and `formats` are always present in `omissions`, including `0` and
/// `[]`. Omit `withheld_folders` when empty, `unexamined_roots` when zero and
/// `truncated` when false. A format's `paths` is a sample, omitted when empty.
/// Its `files` exceeds the sample length whenever paths were cut.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexOmissions {
    /// Every file that its format keeps out, also where `formats` is cut.
    pub files: u64,
    /// Most files first, then by extension. `paths` holds a few examples of
    /// `files`.
    pub formats: Vec<OmittedFormat>,
    /// Branches left out because their own ignore rules could not be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withheld_folders: Vec<String>,
    /// Source roots that nothing here describes, because no complete scan has
    /// examined them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unexamined_roots: u64,
    /// `formats` or `withheld_folders` does not list everything.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// A count per format, made before anything is indexed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LikelyFormat {
    pub extension: String,
    pub files: u64,
}

/// Files that indexing would probably leave out of folders that nobody approved
/// yet. They are judged from their names, so some may turn out to hold text.
/// Never holds a path. `formats` lists the most files first, then by extension.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum LikelyOmissions {
    /// Every admitted file was seen.
    Complete {
        files: u64,
        formats: Vec<LikelyFormat>,
        /// `formats` does not list everything.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
    },
    /// A limit ended the look early. The folders may hold more.
    Partial {
        files: u64,
        formats: Vec<LikelyFormat>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
    },
    /// The folders could not be looked at.
    Unavailable {},
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Paths admitted while the byte bound allows.
struct Paths(usize);

impl Paths {
    fn admit(&mut self, path: &str) -> bool {
        let next = self.0.saturating_add(path.len());
        let admitted = next <= MAX_PATH_BYTES;
        if admitted {
            self.0 = next;
        }
        admitted
    }
}

fn indexed(alias: &str, path: &str) -> String {
    match (alias.is_empty(), path.is_empty()) {
        (true, true) => ".".into(),
        (true, false) => path.into(),
        (false, true) => format!("@{alias}"),
        (false, false) => format!("@{alias}/{path}"),
    }
}

/// The largest formats first, ties in order of extension, and whether any is
/// left out.
fn largest<T>(formats: BTreeMap<&str, (u64, T)>) -> (Vec<(&str, u64, T)>, bool) {
    let cut = formats.len() > MAX_FORMATS;
    let mut formats: Vec<_> = formats
        .into_iter()
        .map(|(extension, (files, rest))| (extension, files, rest))
        .collect();
    formats.sort_by_key(|(extension, files, _)| (Reverse(*files), *extension));
    formats.truncate(MAX_FORMATS);
    (formats, cut)
}

impl IndexOmissions {
    pub fn of(roots: &[ExaminedRoot<'_>], unexamined_roots: u64) -> Self {
        let mut bytes = Paths(0);
        let mut report = Self {
            unexamined_roots,
            ..Self::default()
        };
        // Withheld branches first: they hide every file below them.
        for root in roots {
            let withheld = root
                .boundaries
                .gaps
                .iter()
                .filter(|gap| gap.reason == BoundaryGapReason::IgnoreRulesUnavailable);
            for gap in withheld {
                let path = indexed(root.alias, &gap.path);
                if report.withheld_folders.len() < MAX_WITHHELD_FOLDERS && bytes.admit(&path) {
                    report.withheld_folders.push(path);
                } else {
                    report.truncated = true;
                }
            }
            // Past its own bound, a roster no longer says which branches it met.
            report.truncated |= root.boundaries.unlocalized.is_some();
        }
        let mut formats = BTreeMap::<&str, (u64, Vec<String>)>::new();
        for root in roots {
            report.files = report.files.saturating_add(root.omitted.files());
            for format in &root.omitted.formats {
                let (files, paths) = formats.entry(&format.extension).or_default();
                *files = files.saturating_add(format.files);
                let room = MAX_EXAMPLES - paths.len();
                paths.extend(
                    format
                        .paths
                        .iter()
                        .take(room)
                        .map(|path| indexed(root.alias, path)),
                );
            }
        }
        let (formats, cut) = largest(formats);
        report.truncated |= cut;
        report.formats = formats
            .into_iter()
            .map(|(extension, files, mut paths)| {
                paths.retain(|path| bytes.admit(path));
                OmittedFormat {
                    extension: extension.into(),
                    files,
                    paths,
                }
            })
            .collect();
        report
    }
}

impl LikelyOmissions {
    /// `complete` is false when a limit ended the look at any of the folders, or
    /// one of them was refused.
    pub fn of(roots: &[OmittedFiles], complete: bool) -> Self {
        let mut counts = BTreeMap::<&str, (u64, ())>::new();
        for format in roots.iter().flat_map(|root| &root.formats) {
            let (files, ()) = counts.entry(&format.extension).or_default();
            *files = files.saturating_add(format.files);
        }
        let files = roots
            .iter()
            .fold(0, |sum: u64, root| sum.saturating_add(root.files()));
        let (formats, truncated) = largest(counts);
        let formats = formats
            .into_iter()
            .map(|(extension, files, ())| LikelyFormat {
                extension: extension.into(),
                files,
            })
            .collect();
        if complete {
            Self::Complete {
                files,
                formats,
                truncated,
            }
        } else {
            Self::Partial {
                files,
                formats,
                truncated,
            }
        }
    }
}

#[cfg(test)]
mod tests;

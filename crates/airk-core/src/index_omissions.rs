// SPDX-License-Identifier: Apache-2.0
//! What indexing leaves out, in the short form that replies carry. The complete
//! record per source root is [`OmittedFiles`] and [`SourceBoundaries`].
use crate::{
    in_use_files::{InUseFileEntry, InUseFiles},
    omitted_files::{OmittedFiles, OmittedFormat},
    repository_boundaries::{BoundaryGapReason, SourceBoundaries},
    skipped_links::SkippedLinks,
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BTreeMap};

pub const MAX_FORMATS: usize = 8;
/// Example paths for each listed format.
pub const MAX_EXAMPLES: usize = 3;
pub const MAX_WITHHELD_FOLDERS: usize = 8;
/// All paths for formats and withheld folders together.
pub const MAX_PATH_BYTES: usize = 2048;
/// Example held files listed in `in_use_files`.
pub const MAX_IN_USE_EXAMPLES: usize = 8;
/// Separate byte budget for held-file names in `in_use_files`.
pub const MAX_IN_USE_PATH_BYTES: usize = 1024;
/// Example skipped link paths listed in `skipped_links`.
pub const MAX_SKIPPED_LINK_EXAMPLES: usize = 8;
/// Separate byte budget for skipped link names in `skipped_links`.
pub const MAX_SKIPPED_LINK_PATH_BYTES: usize = 1024;

/// One source root of the index, as its last complete scan observed it. `alias`
/// is empty for the primary root.
#[derive(Clone, Copy, Debug)]
pub struct ExaminedRoot<'a> {
    pub alias: &'a str,
    pub boundaries: &'a SourceBoundaries,
    pub omitted: &'a OmittedFiles,
    pub in_use: Option<&'a InUseFiles>,
    pub skipped_links: Option<&'a SkippedLinks>,
}

/// Files that another program held during the last scan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InUseSummary {
    pub total: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stale: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub missing: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<InUseFileEntry>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// Symbolic links and Windows junctions skipped during the last complete scan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkippedLinksSummary {
    pub total: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub directories: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub files: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub other: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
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
    /// Files another program held during the last scan. Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_use_files: Option<InUseSummary>,
    /// Symbolic links and Windows junctions skipped during the last scan.
    /// Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_links: Option<SkippedLinksSummary>,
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
        /// Symbolic links and Windows junctions found in the previewed folders.
        #[serde(default, skip_serializing_if = "is_zero")]
        skipped_links: u64,
    },
    /// A limit ended the look early. The folders may hold more.
    Partial {
        files: u64,
        formats: Vec<LikelyFormat>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
        #[serde(default, skip_serializing_if = "is_zero")]
        skipped_links: u64,
    },
    /// The folders could not be looked at.
    Unavailable {},
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Paths admitted while a byte bound allows.
struct Paths {
    used: usize,
    limit: usize,
}

impl Paths {
    fn new(limit: usize) -> Self {
        Self { used: 0, limit }
    }

    fn admit(&mut self, path: &str) -> bool {
        let next = self.used.saturating_add(path.len());
        let admitted = next <= self.limit;
        if admitted {
            self.used = next;
        }
        admitted
    }
}

pub(crate) fn indexed(alias: &str, path: &str) -> String {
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
        let mut bytes = Paths::new(MAX_PATH_BYTES);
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
        let mut in_use_stale = 0u64;
        let mut in_use_missing = 0u64;
        let mut in_use_files = Vec::new();
        let mut in_use_bytes = Paths::new(MAX_IN_USE_PATH_BYTES);
        let mut in_use_truncated = false;
        for root in roots {
            let Some(held) = root.in_use else {
                continue;
            };
            in_use_stale = in_use_stale.saturating_add(held.stale);
            in_use_missing = in_use_missing.saturating_add(held.missing);
            in_use_truncated |= held.is_truncated();
            for entry in &held.entries {
                let path = indexed(root.alias, &entry.path);
                if in_use_files.len() < MAX_IN_USE_EXAMPLES && in_use_bytes.admit(&path) {
                    in_use_files.push(InUseFileEntry {
                        path,
                        stale: entry.stale,
                    });
                } else {
                    in_use_truncated = true;
                }
            }
        }
        let in_use_total = in_use_stale.saturating_add(in_use_missing);
        if in_use_total > 0 {
            in_use_truncated |= (in_use_files.len() as u64) < in_use_total;
            report.in_use_files = Some(InUseSummary {
                total: in_use_total,
                stale: in_use_stale,
                missing: in_use_missing,
                files: in_use_files,
                truncated: in_use_truncated,
            });
        }
        let mut links_dirs = 0u64;
        let mut links_files = 0u64;
        let mut links_other = 0u64;
        let mut link_paths = Vec::new();
        let mut link_bytes = Paths::new(MAX_SKIPPED_LINK_PATH_BYTES);
        let mut links_truncated = false;
        for root in roots {
            let Some(skipped) = root.skipped_links else {
                continue;
            };
            links_dirs = links_dirs.saturating_add(skipped.directories);
            links_files = links_files.saturating_add(skipped.files);
            links_other = links_other.saturating_add(skipped.other);
            links_truncated |= skipped.is_truncated();
            for entry in &skipped.entries {
                let path = indexed(root.alias, &entry.path);
                if link_paths.len() < MAX_SKIPPED_LINK_EXAMPLES && link_bytes.admit(&path) {
                    link_paths.push(path);
                } else {
                    links_truncated = true;
                }
            }
        }
        let links_total = links_dirs
            .saturating_add(links_files)
            .saturating_add(links_other);
        if links_total > 0 {
            links_truncated |= (link_paths.len() as u64) < links_total;
            report.skipped_links = Some(SkippedLinksSummary {
                total: links_total,
                directories: links_dirs,
                files: links_files,
                other: links_other,
                paths: link_paths,
                truncated: links_truncated,
            });
        }
        report
    }
}

impl LikelyOmissions {
    /// `complete` is false when a limit ended the look at any of the folders, or
    /// one of them was refused.
    pub fn of(roots: &[OmittedFiles], complete: bool) -> Self {
        Self::of_with_links(roots, 0, complete)
    }

    pub fn of_with_links(roots: &[OmittedFiles], skipped_links: u64, complete: bool) -> Self {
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
                skipped_links,
            }
        } else {
            Self::Partial {
                files,
                formats,
                truncated,
                skipped_links,
            }
        }
    }
}

#[cfg(test)]
mod tests;

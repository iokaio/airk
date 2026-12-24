// SPDX-License-Identifier: Apache-2.0
//! What the profile rules may read: one member's admitted files at one
//! publication, and the saved text of a file. Nothing here touches the live
//! source tree, runs a build or follows a path outside the index.
use airk_core::{
    agent_assist::test_catalog,
    identity::{RevisionToken, Sha256Digest},
    index_catalog::IndexId,
    location_selection::Location,
    location_tree::{TreeRoot, split},
};
use airk_store::current::{CurrentRead, postings::Lookup};
use anyhow::{Context, Result};
use std::{collections::BTreeMap, fmt, sync::Arc};

/// Admitted files listed for one member. A longer inventory is read up to
/// this bound and its sections report a lower bound.
pub(crate) const MAX_PROFILE_FILES: usize = 200_000;
/// Paths asked of the index in one lookup page.
const LOOKUP_PAGE: usize = 10_000;

/// The deadline passed. The profile keeps what completed and reports the rest
/// as a time gap; it is never an empty answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Interrupted;

impl fmt::Display for Interrupted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the profile's deadline passed")
    }
}

impl std::error::Error for Interrupted {}

/// Whether an error is the deadline rather than a failed read.
pub(super) fn interrupted(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Interrupted>().is_some()
}

/// One indexed file and its indexed language label, `""` when it has none.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct IndexedFile {
    pub at: Location,
    pub language: String,
}

/// Why a listing stopped before the end of the admitted inventory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    /// [`MAX_PROFILE_FILES`] admitted files were listed.
    Size,
    /// The deadline passed.
    Time,
}

/// The admitted files of one member, in location order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FileList {
    pub files: Vec<IndexedFile>,
    /// Set when the listing stopped early. Completeness is about the admitted
    /// inventory: excluded files never count against the bound.
    pub cut: Option<Cut>,
}

/// The two bounds of one saved-text read: the source text itself, and the
/// stored object that holds it, which can be larger than the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextLimits {
    pub text: usize,
    pub object: usize,
}

/// The saved text of one indexed file and the hash of its indexed bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedText {
    pub text: String,
    pub content_hash: Sha256Digest,
}

/// One selected member at one publication, read after the service resolved
/// access and the selection.
pub(crate) trait ProfileEvidence {
    fn index_id(&self) -> IndexId;
    /// The publication every citation of this member names.
    fn revision(&self) -> RevisionToken;
    /// The indexed files that `admits` accepts, filtered inside the bounded
    /// lookup so excluded files never use the bound. `expired` is checked
    /// throughout; when it reports true the listing stops with [`Cut::Time`].
    fn files(
        &self,
        admits: &dyn Fn(&Location) -> bool,
        expired: &dyn Fn() -> bool,
    ) -> Result<FileList>;
    /// The saved text usable for overview rules. Lexical-only sources, files
    /// without retained UTF-8, and oversized files yield `None`. A failed
    /// read is an error.
    fn text(&self, at: &Location, limits: TextLimits) -> Result<Option<SavedText>>;
    /// Whether a file is published at exactly `at`. A directory is not one,
    /// also when it is the top of what is admitted.
    fn is_file(&self, at: &Location) -> Result<bool>;
}

/// The spelling the member published for a location: the path itself in the
/// primary root, and `@alias/…` below any other. `None` when that spelling
/// names another place: a path a manifest writes below `@notes` in the primary
/// root spells like the root registered as `notes`, which is not where it is.
/// A primary folder whose `@` name no root has registered keeps its spelling.
pub(super) fn spelled(roots: &[TreeRoot], at: &Location) -> Option<String> {
    let root = roots
        .iter()
        .find(|root| root.source_root_id == at.source_root_id)?;
    let path = match root.aliases.first() {
        None => at.path.clone(),
        Some(_) => root.spell(&at.path),
    };
    split(roots, &path)
        .is_some_and(|(named, rest)| named.source_root_id == root.source_root_id && rest == at.path)
        .then_some(path)
}

/// Indexed paths with their locations, and why the listing stopped early.
type Listed = (Vec<(String, Location)>, Option<Cut>);

/// [`ProfileEvidence`] over one publication that the caller pinned.
pub(crate) struct CurrentEvidence {
    read: Arc<CurrentRead>,
    index_id: IndexId,
    revision: RevisionToken,
    roots: Vec<TreeRoot>,
}

impl CurrentEvidence {
    /// `roots` are the member's roots as the publication spells them.
    pub(crate) fn new(
        read: Arc<CurrentRead>,
        index_id: IndexId,
        roots: Vec<TreeRoot>,
    ) -> Result<Self> {
        let revision = crate::current::runtime::revision(read.token()?);
        Ok(Self {
            read,
            index_id,
            revision,
            roots,
        })
    }

    /// The location of an indexed path, or `None` below a root this member
    /// does not report. A folder of the primary root may itself be named
    /// `@scope`, so only a registered alias names another root.
    pub(super) fn location(&self, path: &str) -> Option<Location> {
        let (root, path) = split(&self.roots, path)?;
        Some(Location {
            index_id: self.index_id,
            source_root_id: root.source_root_id,
            path: path.to_owned(),
        })
    }

    fn path(&self, at: &Location) -> Option<String> {
        (at.index_id == self.index_id)
            .then(|| spelled(&self.roots, at))
            .flatten()
    }

    /// Admitted paths of one lookup, at most `cap`.
    fn paths(
        &self,
        lookup: Lookup<'_>,
        admits: &dyn Fn(&Location) -> bool,
        expired: &dyn Fn() -> bool,
        cap: usize,
    ) -> Result<Listed> {
        let mut found: Vec<(String, Location)> = Vec::new();
        let mut after: Option<String> = None;
        loop {
            // One more than the room left, so a full bound is told from the end.
            let room = cap + 1 - found.len();
            let page = self.read.lookup_paths_filtered_checked(
                lookup,
                "",
                after.as_deref(),
                room.min(LOOKUP_PAGE),
                |path| Ok(self.location(path).is_some_and(|at| admits(&at))),
                || {
                    if expired() {
                        Err(Interrupted.into())
                    } else {
                        Ok(())
                    }
                },
            );
            let page = match page {
                Ok(page) => page,
                Err(error) if interrupted(&error) => return Ok((found, Some(Cut::Time))),
                Err(error) => return Err(error),
            };
            found.extend(page.paths.into_iter().filter_map(|path| {
                let at = self.location(&path)?;
                Some((path, at))
            }));
            if found.len() > cap {
                found.truncate(cap);
                return Ok((found, Some(Cut::Size)));
            }
            match page.next_after {
                Some(next) => after = Some(next),
                None => return Ok((found, None)),
            }
        }
    }
}

impl ProfileEvidence for CurrentEvidence {
    fn index_id(&self) -> IndexId {
        self.index_id
    }

    fn revision(&self) -> RevisionToken {
        self.revision
    }

    fn files(
        &self,
        admits: &dyn Fn(&Location) -> bool,
        expired: &dyn Fn() -> bool,
    ) -> Result<FileList> {
        self.files_bounded(admits, expired, MAX_PROFILE_FILES)
    }

    fn text(&self, at: &Location, limits: TextLimits) -> Result<Option<SavedText>> {
        self.saved_text(at, limits)
    }

    fn is_file(&self, at: &Location) -> Result<bool> {
        // The spelling of a root is empty or its alias, and names no file.
        Ok(match self.path(at) {
            Some(path) if !at.path.is_empty() => self.read.artifact(&path)?.is_some(),
            _ => false,
        })
    }
}

impl CurrentEvidence {
    /// Whether an admitted file is published at `at` or below it. The file
    /// that proves the place is itself inside the selection, so a directory
    /// whose files are all excluded is told apart from an absent one by
    /// nothing. The primary root is proved only by its own files.
    pub(super) fn holds(
        &self,
        at: &Location,
        admits: &dyn Fn(&Location) -> bool,
        expired: &dyn Fn() -> bool,
    ) -> Result<bool> {
        let Some(path) = self.path(at) else {
            return Ok(false);
        };
        if admits(at) && self.is_file(at)? {
            return Ok(true);
        }
        let below = if path.is_empty() {
            path
        } else {
            format!("{path}/")
        };
        let found = self.read.lookup_paths_filtered_checked(
            Lookup::Files,
            &below,
            None,
            1,
            |path| {
                Ok(self
                    .location(path)
                    .is_some_and(|file| file.source_root_id == at.source_root_id && admits(&file)))
            },
            || {
                if expired() {
                    Err(Interrupted.into())
                } else {
                    Ok(())
                }
            },
        )?;
        Ok(!found.paths.is_empty())
    }

    /// [`ProfileEvidence::files`] with its bound as a parameter.
    pub(super) fn files_bounded(
        &self,
        admits: &dyn Fn(&Location) -> bool,
        expired: &dyn Fn() -> bool,
        cap: usize,
    ) -> Result<FileList> {
        let (paths, mut cut) = self.paths(Lookup::Files, admits, expired, cap)?;
        let mut languages: BTreeMap<String, String> = BTreeMap::new();
        for language in test_catalog::catalog().languages() {
            if cut == Some(Cut::Time) {
                break;
            }
            let (labeled, stopped) =
                self.paths(Lookup::Language(language), admits, expired, cap)?;
            for (path, _) in labeled {
                languages.insert(path, language.to_owned());
            }
            // A later time cut outranks an earlier size cut and stops the
            // lookups; the labels found so far are kept.
            cut = match stopped {
                Some(Cut::Time) => Some(Cut::Time),
                _ => cut.or(stopped),
            };
        }
        let mut files: Vec<IndexedFile> = paths
            .into_iter()
            .map(|(path, at)| IndexedFile {
                language: languages.get(&path).cloned().unwrap_or_default(),
                at,
            })
            .collect();
        files.sort();
        Ok(FileList { files, cut })
    }

    fn saved_text(&self, at: &Location, limits: TextLimits) -> Result<Option<SavedText>> {
        let Some(path) = self.path(at) else {
            return Ok(None);
        };
        let Some(compact) = self.read.artifact(&path)? else {
            return Ok(None);
        };
        if compact.parse_status.starts_with("partial-text-only:")
            || compact.bytes > limits.text
            || !self.read.retained_source_available(&compact)
        {
            return Ok(None);
        }
        // The stored object has its own bound: a text within its limit can
        // still be held in a larger object, which is a gap, not a failure.
        let Some(object) = compact.retained.as_ref().map(|r| r.object_bytes) else {
            return Ok(None);
        };
        if object > limits.object {
            return Ok(None);
        }
        let bytes = self
            .read
            .read_retained_source_bounded(&compact, limits.object as u64)?;
        if bytes.len() > limits.text {
            return Ok(None);
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return Ok(None);
        };
        let content_hash = compact
            .content_hash
            .parse()
            .context("indexed content hash is malformed")?;
        Ok(Some(SavedText { text, content_hash }))
    }
}

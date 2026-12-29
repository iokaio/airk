// SPDX-License-Identifier: Apache-2.0
//! What one folder knows of a cited file: whether it is still at its place,
//! and which files have its content now. Every answer rests on a look at the
//! live file. The index says where to look, and no file that it does not hold
//! is read.
use super::{digest, own_spelling};
use airk_core::{
    evidence_read::{
        CitedFileState, EvidenceMember, EvidenceRefused, MAX_NAMED_COPIES, MemberCopies,
    },
    evidence_reference::PublishedPlace,
    identity::Sha256Digest,
    index_catalog::SourceRootId,
    location_selection::Location,
    location_tree::split,
    read_scope::ReadAudience,
    scoped_reads::{CompiledReadScope, ScopeReadRefused},
    verification::SourceCheckState,
};
use airk_ingest::{
    remembered_folders::RememberedFolders,
    root_identity::{RootIdentity, roots_digest},
};
use airk_store::current::{CurrentRead, postings::Lookup};
use anyhow::{Result, ensure};
use std::{collections::BTreeMap, path::Path, time::Instant};

/// Bytes that one answer may hash, which is also the longest file it compares.
const MAX_HASHED_BYTES: u64 = 256 * 1024 * 1024;

/// How far one answer looks for copies.
#[derive(Clone, Copy)]
pub(super) struct Sought {
    /// Indexed files of the selection that one page compares, and holds.
    page: usize,
    /// Pages. A larger selection is a cut.
    pages: usize,
    /// Files with the cited content that are checked live.
    checked: usize,
}

impl Sought {
    pub(super) const fn service() -> Self {
        Self {
            page: 1_024,
            pages: 256,
            checked: 64,
        }
    }
}

/// The source roots of a folder, each proved to be the directory that its last
/// complete scan read.
struct AdmittedRoots {
    primary: String,
    extra: BTreeMap<String, String>,
    known: BTreeMap<String, RootIdentity>,
    /// Folders that nothing is read from, whatever their names are now.
    remembered: RememberedFolders,
}

impl AdmittedRoots {
    /// None when nothing proves it: no complete scan has recorded the roots, or
    /// one of them is another directory now or cannot be identified.
    fn of(read: &CurrentRead, remembered: &RememberedFolders) -> Result<Option<Self>> {
        let configured = read.collection_state()?.ok_or(ScopeReadRefused)?;
        let primary = read.head().scope.root.clone();
        let extra = configured.configuration.roots;
        let Some(recorded) = read.reconciliation()?.and_then(|scan| scan.roots) else {
            return Ok(None);
        };
        let mut known = BTreeMap::new();
        for root in std::iter::once(&primary).chain(extra.values()) {
            let Ok(identity) = RootIdentity::of(Path::new(root)) else {
                return Ok(None);
            };
            known.insert(root.clone(), identity);
        }
        Ok((roots_digest(known.values()) == recorded).then_some(Self {
            primary,
            extra,
            known,
            remembered: remembered.clone(),
        }))
    }

    /// The live state of one indexed spelling against `expected`. Without it
    /// nothing is read, and only `Missing` says something.
    fn look(
        &self,
        path: &str,
        expected: Option<Sha256Digest>,
        bytes: &mut u64,
        deadline: Instant,
    ) -> Result<SourceCheckState> {
        if Instant::now() >= deadline {
            return Ok(SourceCheckState::BudgetExhausted);
        }
        let location = airk_store::roots::source_location(&self.primary, &self.extra, path)?;
        let Some(identity) = self.known.get(&location.root) else {
            return Ok(SourceCheckState::Unreadable);
        };
        let check = airk_ingest::verify_admitted_source(
            Path::new(&location.root),
            identity,
            Path::new(&location.relative_path),
            &self.remembered,
            expected,
            *bytes,
            deadline,
            &|| false,
        );
        *bytes = bytes.saturating_sub(check.bytes_read);
        Ok(check.state)
    }
}

/// Judge the cited file at its own place.
///
/// No byte is read of a file that the index does not hold. The owner is told
/// whether anything lies at such a place, so a removed file can be looked for.
/// An agent is told only that the index does not hold it, and only when the
/// whole folder is open to it: the disk is not looked at, so a place that a
/// rule keeps out answers like one that never was.
pub(super) fn state(
    read: &CurrentRead,
    remembered: &RememberedFolders,
    member: &EvidenceMember,
    narrowed: &CompiledReadScope,
    at: &Location,
    expected: Sha256Digest,
    deadline: Instant,
) -> Result<CitedFileState> {
    let path = own_spelling(&member.roots, at)
        .filter(|path| read.accepts_path(path) && narrowed.allows_path(path))
        .ok_or(EvidenceRefused::ReferenceNotFound)?;
    let indexed = read.artifact(&path)?.is_some();
    if !indexed && member.audience == ReadAudience::Agent {
        let roots: Vec<SourceRootId> = member
            .roots
            .iter()
            .map(|root| root.source_root_id)
            .collect();
        ensure!(
            !read.source_policy_withholds() && member.selection.whole_folder(&roots),
            EvidenceRefused::ReferenceNotFound
        );
        return Ok(CitedFileState::NotIndexed);
    }
    let Some(roots) = AdmittedRoots::of(read, remembered)? else {
        return Ok(CitedFileState::Unchecked);
    };
    let mut bytes = MAX_HASHED_BYTES;
    let found = roots.look(&path, indexed.then_some(expected), &mut bytes, deadline)?;
    Ok(match found {
        SourceCheckState::Missing if indexed => CitedFileState::Gone,
        SourceCheckState::Missing => CitedFileState::Absent,
        _ if !indexed => CitedFileState::NotIndexed,
        SourceCheckState::Matched => CitedFileState::Matched,
        SourceCheckState::Mismatch => CitedFileState::Changed,
        _ => CitedFileState::Unchecked,
    })
}

/// The indexed files of the selection with this content that hold it now. The
/// index is compared one page after another, and only files that the reader may
/// read count for its bounds.
#[allow(clippy::too_many_arguments)]
pub(super) fn copies(
    read: &CurrentRead,
    remembered: &RememberedFolders,
    member: &EvidenceMember,
    narrowed: &CompiledReadScope,
    expected: Sha256Digest,
    bounds: Sought,
    deadline: Instant,
    stopped: &super::Stopped,
) -> Result<MemberCopies> {
    let cut = |found: MemberCopies| MemberCopies {
        complete: false,
        ..found
    };
    let mut found = MemberCopies {
        places: Vec::new(),
        count: 0,
        complete: true,
        contradicted: false,
    };
    let Some(roots) = AdmittedRoots::of(read, remembered)? else {
        return Ok(cut(found));
    };
    let mut bytes = MAX_HASHED_BYTES;
    let mut checked = 0;
    let mut after: Option<String> = None;
    for _ in 0..bounds.pages {
        let page = read.lookup_paths_filtered_checked(
            Lookup::Files,
            "",
            after.as_deref(),
            bounds.page,
            |path| Ok(narrowed.allows_path(path) && split(&member.roots, path).is_some()),
            || {
                ensure!(!stopped(), OutOfTime);
                Ok(())
            },
        );
        let page = match page {
            Err(error) if error.is::<OutOfTime>() || stopped() => return Ok(cut(found)),
            page => page?,
        };
        for path in &page.paths {
            if stopped() {
                return Ok(cut(found));
            }
            let Some(compact) = read.artifact(path)? else {
                continue;
            };
            if digest(&compact.content_hash)? != expected {
                continue;
            }
            if checked == bounds.checked {
                return Ok(cut(found));
            }
            checked += 1;
            match roots.look(path, Some(expected), &mut bytes, deadline)? {
                SourceCheckState::Matched => {
                    let (root, relative) =
                        split(&member.roots, path).ok_or(EvidenceRefused::ReferenceNotFound)?;
                    found.count += 1;
                    found.places.push(PublishedPlace {
                        at: Location {
                            index_id: member.index_id,
                            source_root_id: root.source_root_id,
                            path: relative.to_owned(),
                        },
                        path: path.clone(),
                    });
                    found.places.sort_by(|one, two| one.at.cmp(&two.at));
                    found.places.truncate(MAX_NAMED_COPIES);
                }
                SourceCheckState::Mismatch | SourceCheckState::Missing => {
                    found.contradicted = true;
                }
                SourceCheckState::ChangedDuringCheck => {
                    found.contradicted = true;
                    found.complete = false;
                }
                _ => found.complete = false,
            }
        }
        match page.next_after {
            Some(next) => after = Some(next),
            None => return Ok(found),
        }
    }
    Ok(cut(found))
}

/// The look for copies ran out of time.
#[derive(Debug)]
struct OutOfTime;

impl std::fmt::Display for OutOfTime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the look for copies ran out of time")
    }
}

impl std::error::Error for OutOfTime {}

#[cfg(test)]
mod tests;

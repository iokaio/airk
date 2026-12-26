// SPDX-License-Identifier: Apache-2.0
//! What the catalog observes about a registered source root: its reviewed
//! identity, its directories and its repositories. Nothing is opened or walked.
use super::{
    look::{Disk, Wanted},
    *,
};
use airk_core::{
    group_rules::{GroupRule, GroupRuleDraft, RootObservation, RootWitness, RuleMode},
    index_catalog::SourceRootId,
    repository_boundaries::SourceBoundaries,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// The part of `airk_process::root_identity::RootIdentity` that the catalog uses.
pub(super) struct Identity {
    /// The volume and file number: the directory object, whatever its path.
    pub object: (u64, u128),
    pub canonical_bytes: Vec<u8>,
}

/// Read through the one native function. An error means the directory cannot be
/// identified now, so reviews and availability reads fail closed.
pub(super) fn identity(directory: &Path) -> Result<Identity> {
    let root = airk_process::root_identity::RootIdentity::of(directory)?;
    Ok(Identity {
        object: (root.volume, root.file),
        canonical_bytes: root.canonical_bytes(),
    })
}

/// The directory `path` below `root`, spelled as the system spells it now,
/// with its witness. `None` when it is not a directory that the scanner can
/// reach, or the system places it outside the root. On a case-insensitive
/// volume another spelling of the same directory gives the same answer.
pub(super) fn located(root: &Path, path: &str) -> Option<(String, RootWitness)> {
    below_while(root, path, &|| true)?.located
}

/// What is at `path` below `root`, for a caller that may leave: `None` once it
/// no longer `waits`, which is asked before each call into the file system.
pub(super) fn below_while(
    root: &Path,
    path: &str,
    waits: &dyn Fn() -> bool,
) -> Option<super::look::Below> {
    let directory = directory_while(root, path, waits)?;
    let located = directory
        .then(|| spelled_while(root, path, waits))
        .flatten();
    waits().then_some(super::look::Below { directory, located })
}

fn spelled_while(
    root: &Path,
    path: &str,
    waits: &dyn Fn() -> bool,
) -> Option<(String, RootWitness)> {
    let identity = |at: &Path| {
        waits()
            .then(|| airk_process::root_identity::RootIdentity::of(at).ok())
            .flatten()
    };
    let base = identity(root)?;
    let at = path
        .split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |at, part| at.join(part));
    let found = identity(&at)?;
    let below = Path::new(&found.path)
        .strip_prefix(Path::new(&base.path))
        .ok()?;
    let spelled = below
        .components()
        .map(|part| match part {
            std::path::Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?
        .join("/");
    Some((spelled, RootWitness::of(&found.canonical_bytes())))
}

/// Whether `path` below `root` is a directory that the scanner can reach. A
/// link is another location, so it does not count.
pub(super) fn directory(root: &Path, path: &str) -> bool {
    directory_while(root, path, &|| true) == Some(true)
}

/// [`directory`], for a caller that may leave: `None` once it no longer `waits`.
fn directory_while(root: &Path, path: &str, waits: &dyn Fn() -> bool) -> Option<bool> {
    let mut at = root.to_path_buf();
    let parts = path.split('/').filter(|part| !part.is_empty()).map(Some);
    for part in std::iter::once(None).chain(parts) {
        if !waits() {
            return None;
        }
        at.extend(part);
        if !std::fs::symlink_metadata(&at).is_ok_and(|metadata| metadata.is_dir()) {
            return Some(false);
        }
    }
    Some(true)
}

/// What one look at a registered root found.
pub struct RootLook {
    /// `None` when the root cannot be identified now.
    pub witness: Option<RootWitness>,
    /// For each path asked, whether it is a directory that the scanner can reach.
    pub directories: Vec<bool>,
}

/// Look at a root and at directories below it, without the registry. Each call
/// into the file system can hang with its drive, so the caller runs this where
/// nothing else waits. `None` once the caller no longer `waits`, which is asked
/// before the first call and before each later one.
pub fn look_at(root: &Path, paths: &[String], waits: &dyn Fn() -> bool) -> Option<RootLook> {
    if !waits() {
        return None;
    }
    let witness = (identity(root).ok()).map(|root| RootWitness::of(&root.canonical_bytes));
    let directories = match witness {
        Some(_) => (paths.iter())
            .map(|path| directory_while(root, path, waits))
            .collect::<Option<_>>()?,
        None => vec![false; paths.len()],
    };
    Some(RootLook {
        witness,
        directories,
    })
}

/// The publication of a folder could not be read, so nothing is known about its
/// repositories. A read refuses; a background review waits for the next scan.
#[derive(Debug)]
pub(super) struct RosterUnavailable;

impl std::fmt::Display for RosterUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the repositories of the folder cannot be read now")
    }
}
impl std::error::Error for RosterUnavailable {}

type Rosters = BTreeMap<SourceRootId, SourceBoundaries>;

/// The published repository rosters of one folder, when a full scan of exactly
/// the registered directories produced the publication being read. A root
/// without an entry in them was not examined by that scan.
///
/// `None` when nothing proves that: the folder has no publication, the
/// publication has no scan record, the record names another publication, or it
/// covers another set of roots. Such a folder waits for its next full scan.
/// A collection that cannot be opened now is [`RosterUnavailable`]; a stored
/// record or roster that does not decode is an ordinary error.
fn boundaries(db: &Connection, index: IndexId, disk: Disk<'_>) -> Result<Option<Rosters>> {
    let (root, data, collection): (String, String, String) = db.query_row(
        "SELECT backing_root,data_root,collection FROM index_definitions WHERE id=?1",
        [index.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if !Path::new(&data)
        .join("collections-1.4")
        .join(&collection)
        .try_exists()?
    {
        return Ok(None);
    }
    let Some(read) =
        current_read(Path::new(&data), &root, &collection).context(RosterUnavailable)?
    else {
        return Ok(None);
    };
    let token = read.token()?;
    let scanned = read
        .reconciliation()?
        .filter(|scan| {
            scan.publication.incarnation == token.incarnation
                && scan.publication.generation == token.sequence
                && scan.publication.revision == token.digest
        })
        .and_then(|scan| scan.roots);
    Ok(match scanned {
        Some(roots) if registered_roots(db, index, disk)? == Some(roots) => {
            Some(read.source_boundaries()?)
        }
        _ => None,
    })
}

/// The last complete scan proves root identities even after a later batch
/// publishes in the same index incarnation.
pub fn exclusion_roots_digest(
    registration: &airk_core::service::ProjectRegistration,
) -> Result<Option<Sha256Digest>> {
    let Some(read) = current_read(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?
    else {
        return Ok(None);
    };
    let incarnation = read.token()?.incarnation;
    Ok(read
        .reconciliation()?
        .filter(|scan| scan.publication.incarnation == incarnation)
        .and_then(|scan| scan.roots))
}

/// The current read of a folder's index, or `None` before its first publication.
pub(super) fn current_read(
    data: &Path,
    root: &str,
    collection: &str,
) -> Result<Option<std::sync::Arc<crate::current::CurrentRead>>> {
    let selected =
        crate::service::collection::Collection::existing(data, root, collection)?.select()?;
    let Some(scope) = selected.store.current_scope(root, collection)? else {
        return Ok(None);
    };
    Ok(Some(selected.store.current_read(&scope)?))
}

/// The registered roots as a full scan digests them, or `None` when one of them
/// cannot be identified now.
fn registered_roots(
    db: &Connection,
    index: IndexId,
    disk: Disk<'_>,
) -> Result<Option<Sha256Digest>> {
    let roots = enabled_roots(db, index)?
        .iter()
        .map(|root| disk.identity(root))
        .collect::<Result<Option<Vec<_>>>>()?;
    Ok(roots.map(airk_core::index_freshness::scanned_roots_digest))
}

/// The directories that a full scan of the folder covers.
fn enabled_roots(db: &Connection, index: IndexId) -> Result<Vec<PathBuf>> {
    Ok(db
        .prepare(
            "SELECT substr(canonical_path,1,32769) FROM index_sources WHERE index_id=?1 AND enabled=1",
        )?
        .query_map([index.to_string()], |row| {
            row.get::<_, String>(0).map(PathBuf::from)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Everything that a review of `rules` asks about directories.
pub(super) fn wanted<'a>(
    db: &Connection,
    rules: impl IntoIterator<Item = &'a GroupRule>,
) -> Result<Wanted> {
    let mut wanted = Wanted::default();
    // A stored reason stays, so nothing is asked for such a rule.
    for rule in rules.into_iter().filter(|rule| rule.review.is_none()) {
        let Registered::At(root) = registered(db, rule.at.index_id, rule.at.source_root_id)? else {
            continue;
        };
        wanted.below(Path::new(&root), &rule.at.path);
        if rule.mode == RuleMode::Repository {
            for root in enabled_roots(db, rule.at.index_id)? {
                wanted.root(&root);
            }
        }
    }
    Ok(wanted)
}

/// Where a registered root is now.
pub(super) enum Registered {
    /// The folder or the root left the library.
    Removed,
    /// A change of the folder's sources is not complete.
    Pending,
    At(String),
}

pub(super) fn registered(
    db: &Connection,
    index: IndexId,
    source: SourceRootId,
) -> Result<Registered> {
    let row: Option<(bool, String, Option<bool>, Option<String>)> = db
        .query_row(
            "SELECT i.tombstone,i.source_import_state,s.enabled,substr(s.canonical_path,1,32769) FROM index_definitions i LEFT JOIN index_sources s ON s.index_id=i.id AND s.id=?2 WHERE i.id=?1",
            params![index.to_string(), source.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    Ok(match row {
        None | Some((true, ..)) => Registered::Removed,
        Some((false, state, ..)) if state != "complete" => Registered::Pending,
        Some((_, _, Some(true), Some(path))) => Registered::At(path),
        Some(_) => Registered::Removed,
    })
}

/// Observations of one review. Every root is identified once.
pub(super) struct Observer<'a> {
    db: &'a Connection,
    disk: Disk<'a>,
    roots: BTreeMap<(IndexId, SourceRootId), (Registered, Option<RootWitness>)>,
    boundaries: BTreeMap<IndexId, Option<Rosters>>,
}

impl<'a> Observer<'a> {
    pub fn new(db: &'a Connection, disk: Disk<'a>) -> Self {
        Self {
            db,
            disk,
            roots: BTreeMap::new(),
            boundaries: BTreeMap::new(),
        }
    }

    /// No full scan of the registered directories describes the publication of
    /// this folder. The next one settles its repositories.
    pub fn awaits_scan(&self, index: IndexId) -> bool {
        matches!(self.boundaries.get(&index), Some(None))
    }

    /// `None` while the sources of the folder are changing.
    pub fn observe(&mut self, rule: &GroupRuleDraft) -> Result<Option<(RootObservation, bool)>> {
        let (index, source) = (rule.at.index_id, rule.at.source_root_id);
        if !self.roots.contains_key(&(index, source)) {
            let place = registered(self.db, index, source)?;
            let witness = match &place {
                Registered::At(path) => self.disk.witness(Path::new(path))?,
                _ => None,
            };
            self.roots.insert((index, source), (place, witness));
        }
        let (place, witness) = &self.roots[&(index, source)];
        let path = match place {
            Registered::Removed => return Ok(Some((RootObservation::Removed, false))),
            Registered::Pending => return Ok(None),
            Registered::At(path) => path,
        };
        let Some(witness) = *witness else {
            return Ok(Some((RootObservation::Unproven, false)));
        };
        let exists = self.disk.directory(Path::new(path), &rule.at.path)?;
        // Only a repository rule reads the publication of the folder.
        let boundaries = if rule.mode == RuleMode::Repository {
            let rosters = match self.boundaries.entry(index) {
                std::collections::btree_map::Entry::Occupied(saved) => saved.into_mut(),
                std::collections::btree_map::Entry::Vacant(empty) => {
                    empty.insert(boundaries(self.db, index, self.disk)?)
                }
            };
            rosters
                .as_ref()
                .and_then(|roots| roots.get(&source))
                .cloned()
        } else {
            None
        };
        Ok(Some((
            RootObservation::Present {
                witness,
                boundaries,
            },
            exists,
        )))
    }
}

#[cfg(test)]
mod tests;

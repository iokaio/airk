// SPDX-License-Identifier: Apache-2.0
//! Storage, review and projection of what agents may read. The fence revision
//! and the policy come from one snapshot; its triggers advance it.
use super::{
    containment::{self, Relations},
    look::{Disk, Look, Wanted},
    root_witness::{Registered, registered},
    *,
};
use airk_core::{
    agent_availability::{
        AgentAvailability, AgentExclusion, AvailabilityImpact, AvailabilityRefused,
        AvailabilityReview, AvailabilitySnapshot, DenialCause, FolderPolicy, ReviewedRoot,
        RootOverlap,
    },
    group_rules::{RootWitness, RuleId},
    index_catalog::{ContextId, SourceRootId},
    location_selection::Location,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

/// The stored record of one folder. A folder without a row is off.
pub(super) fn load(db: &Connection, index: &str) -> Result<AgentAvailability> {
    let (enabled, revision, review): (bool, i64, Option<String>) = db.query_row(
        "SELECT enabled,revision,review FROM agent_availability WHERE index_id=?1",
        [index],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let index_id: IndexId = index.parse()?;
    let pairs = |sql: &str| -> Result<Vec<(String, String, String)>> {
        Ok(db
            .prepare(sql)?
            .query_map([index], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let record = AgentAvailability {
        index_id,
        enabled,
        revision: u64::try_from(revision)?.try_into()?,
        roots: pairs("SELECT source_id,witness,'' FROM agent_availability_roots WHERE index_id=?1 ORDER BY source_id LIMIT 18")?
            .into_iter()
            .map(|(root, witness, _)| {
                Ok(ReviewedRoot {
                    source_root_id: root.parse()?,
                    witness: witness.parse()?,
                })
            })
            .collect::<Result<_>>()?,
        exclusions: db
            .prepare("SELECT id,source_id,substr(path,1,4097),witness FROM agent_availability_exclusions WHERE index_id=?1 ORDER BY source_id,path LIMIT 129")?
            .query_map([index], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?
            .map(|row| {
                let (id, root, path, witness) = row?;
                Ok(AgentExclusion {
                    id: RuleId::try_from(id)?,
                    at: Location {
                        index_id,
                        source_root_id: root.parse()?,
                        path,
                    },
                    witness: witness.map(|witness| witness.parse()).transpose()?,
                })
            })
            .collect::<Result<_>>()?,
        review: review
            .map(|reason| reason.parse::<AvailabilityReview>())
            .transpose()?,
    };
    record.validate()?;
    Ok(record)
}

pub(super) fn optional(db: &Connection, index: IndexId) -> Result<Option<AgentAvailability>> {
    match load(db, &index.to_string()) {
        Ok(record) => Ok(Some(record)),
        Err(error)
            if matches!(
                error.downcast_ref(),
                Some(rusqlite::Error::QueryReturnedNoRows)
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// One live folder with every directory it covers.
struct Folder {
    index_id: IndexId,
    /// Its sources are not changing.
    settled: bool,
    roots: BTreeMap<SourceRootId, PathBuf>,
    record: Option<AgentAvailability>,
    /// Earlier spellings of its exclusions that still deny.
    retired: Vec<Location>,
}

/// Roots of a folder whose sources are changing all count, so that the change
/// cannot uncover a withheld directory.
fn folders(db: &Connection) -> Result<Vec<Folder>> {
    let mut statement = db.prepare(
        "SELECT i.id,i.source_import_state='complete',s.id,s.canonical_path FROM index_definitions i LEFT JOIN index_sources s ON s.index_id=i.id AND (s.enabled=1 OR i.source_import_state<>'complete') WHERE i.tombstone=0 ORDER BY i.id,s.id",
    )?;
    let mut rows = statement.query([])?;
    let mut folders: Vec<Folder> = Vec::new();
    while let Some(row) = rows.next()? {
        let index_id: IndexId = row.get::<_, String>(0)?.parse()?;
        if folders.last().is_none_or(|last| last.index_id != index_id) {
            folders.push(Folder {
                index_id,
                settled: row.get(1)?,
                roots: BTreeMap::new(),
                record: optional(db, index_id)?,
                retired: retired(db, index_id)?,
            });
        }
        let source: Option<String> = row.get(2)?;
        if let (Some(source), Some(folder)) = (source, folders.last_mut()) {
            folder
                .roots
                .insert(source.parse()?, row.get::<_, String>(3)?.into());
        }
    }
    Ok(folders)
}

impl Folder {
    /// The record of an enabled folder that its saved rows do not withhold. Only
    /// its directories can still do that.
    fn unwithheld(&self) -> Option<&AgentAvailability> {
        self.record
            .as_ref()
            .filter(|record| record.enabled && self.saved_review(record).is_none())
    }

    /// What the saved rows alone tell. A stored reason stays.
    fn saved_review(&self, record: &AgentAvailability) -> Option<AvailabilityReview> {
        let same = (record.roots.iter())
            .map(|root| root.source_root_id)
            .eq(self.roots.keys().copied());
        record
            .review
            .or_else(|| (!same).then_some(AvailabilityReview::RootsChanged))
    }

    /// Why an enabled folder is withheld now.
    fn review(&self, disk: Disk<'_>) -> Result<Option<AvailabilityReview>> {
        let Some(record) = self.record.as_ref().filter(|record| record.enabled) else {
            return Ok(None);
        };
        if let Some(saved) = self.saved_review(record) {
            return Ok(Some(saved));
        }
        for root in &record.roots {
            if disk.witness(&self.roots[&root.source_root_id])? != Some(root.witness) {
                return Ok(Some(AvailabilityReview::RootReplaced));
            }
        }
        // The excluded directory must still be the reviewed one, in the
        // spelling that the indexed paths use. A case-only rename or another
        // directory at the path withholds the folder like a missing one.
        for exclusion in &record.exclusions {
            let found = match self.roots.get(&exclusion.at.source_root_id) {
                Some(root) => disk.located(root, &exclusion.at.path)?,
                None => None,
            };
            if !found.is_some_and(|(spelled, witness)| {
                spelled == exclusion.at.path && exclusion.witness == Some(witness)
            }) {
                return Ok(Some(AvailabilityReview::ExclusionMissing));
            }
        }
        Ok(None)
    }

    /// `None` for `disk` asks the saved rows alone.
    fn policy(&self, disk: Option<Disk<'_>>) -> Result<FolderPolicy> {
        let available = self.settled
            && !self.roots.is_empty()
            && self.unwithheld().is_some()
            && match disk {
                Some(disk) => self.review(disk)?.is_none(),
                None => true,
            };
        Ok(FolderPolicy {
            index_id: self.index_id,
            roots: self.roots.keys().copied().collect(),
            available,
            exclusions: self
                .record
                .iter()
                .flat_map(|record| &record.exclusions)
                .map(|exclusion| exclusion.at.clone())
                .chain(self.retired.iter().cloned())
                .collect(),
        })
    }
}

/// Everything that [`snapshot`] asks about directories. With no folder that its
/// directories could still withhold, every folder is withheld already.
pub(super) fn wanted(db: &Connection) -> Result<Wanted> {
    Ok(wanted_by(&folders(db)?))
}

fn wanted_by(folders: &[Folder]) -> Wanted {
    let mut wanted = Wanted::default();
    let open: Vec<_> = folders
        .iter()
        .filter(|folder| folder.settled && !folder.roots.is_empty())
        .filter_map(|folder| Some((folder, folder.unwithheld()?)))
        .collect();
    if open.is_empty() {
        return wanted;
    }
    for root in folders.iter().flat_map(|folder| folder.roots.values()) {
        wanted.place(root);
    }
    for (folder, record) in open {
        for exclusion in &record.exclusions {
            if let Some(root) = folder.roots.get(&exclusion.at.source_root_id) {
                wanted.below(root, &exclusion.at.path);
            }
        }
    }
    wanted
}

/// Which saved root paths lie below each other. Nothing is asked about the
/// directories themselves, so nothing can be uncertain either.
fn saved_relations(roots: &[(SourceRootId, PathBuf)]) -> Relations {
    let mut relations = Relations::default();
    for (outer, above) in roots {
        for (inner, below) in roots.iter().filter(|(inner, _)| inner != outer) {
            if let Ok(path) = below.strip_prefix(above) {
                let names: Vec<_> = path.iter().map(|name| name.to_string_lossy()).collect();
                relations.overlaps.push(RootOverlap {
                    outer: *outer,
                    inner: *inner,
                    path: names.join("/"),
                });
            }
        }
    }
    relations
}

/// The effective shared limit, observed with its fence. The caller holds one
/// read snapshot of the registry.
///
/// Without a `disk` this is what the saved rows alone tell. It describes a
/// change that must not wait for a drive, and never limits a read: a folder can
/// be withheld for a reason that only its directories show.
pub(super) fn snapshot(db: &Connection, disk: Option<Disk<'_>>) -> Result<AvailabilitySnapshot> {
    let revision: i64 = db.query_row(
        "SELECT revision FROM agent_availability_fence WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    let folders = folders(db)?;
    if let Some(disk) = disk {
        disk.expect(&wanted_by(&folders))?;
    }
    let policies = (folders.iter())
        .map(|folder| folder.policy(disk))
        .collect::<Result<Vec<_>>>()?;
    // With nothing on, every folder is withheld whatever holds what.
    let relations = if policies.iter().any(|policy| policy.available) {
        let roots = roots_of(&folders);
        match disk {
            Some(disk) => disk.relations(&roots)?,
            None => saved_relations(&roots),
        }
    } else {
        Default::default()
    };
    // An unproven relation matters when the other folder withholds something.
    let withholds: BTreeSet<_> = policies
        .iter()
        .filter(|policy| !policy.available || !policy.exclusions.is_empty())
        .flat_map(|policy| policy.roots.iter().copied())
        .collect();
    let unproven = relations
        .unproven
        .into_iter()
        .flat_map(|(a, b)| [(a, b), (b, a)])
        .filter(|(_, other)| withholds.contains(other))
        .map(|(root, _)| root)
        .collect();
    Ok(project(
        u64::try_from(revision)?,
        &policies,
        &relations.overlaps,
        unproven,
        &relations.ambiguous,
    ))
}

/// The projection, where a root that may show one directory at more than one
/// position below it (a mount below it, or no known place) withholds itself
/// as soon as it withholds any branch, whoever withholds that branch. The
/// branch could also be reached through another position that no denial names.
pub(super) fn project(
    revision: u64,
    policies: &[FolderPolicy],
    overlaps: &[RootOverlap],
    mut unproven: BTreeSet<SourceRootId>,
    ambiguous: &BTreeSet<SourceRootId>,
) -> AvailabilitySnapshot {
    let first = AvailabilitySnapshot::project(revision, policies, overlaps, &unproven);
    let branched: Vec<_> = ambiguous
        .iter()
        .filter(|root| {
            policies
                .iter()
                .filter(|policy| policy.roots.contains(root))
                .any(|policy| {
                    first.denials(policy.index_id).iter().any(|denial| {
                        denial.at.source_root_id == **root && !denial.at.path.is_empty()
                    })
                })
        })
        .copied()
        .collect();
    if branched.iter().all(|root| unproven.contains(root)) {
        return first;
    }
    unproven.extend(branched);
    AvailabilitySnapshot::project(revision, policies, overlaps, &unproven)
}

fn roots_of<'a>(folders: impl IntoIterator<Item = &'a Folder>) -> Vec<(SourceRootId, PathBuf)> {
    folders
        .into_iter()
        .flat_map(|folder| &folder.roots)
        .map(|(root, path)| (*root, path.clone()))
        .collect()
}

/// Everything that turning a folder on, or saving it while it is on, asks about
/// directories, also for the limit before and after the change.
pub(super) fn wanted_to_enable(
    db: &Connection,
    index: IndexId,
    exclusions: &[Location],
) -> Result<Wanted> {
    let folders = folders(db)?;
    let mut wanted = wanted_by(&folders);
    for root in folders.iter().flat_map(|folder| folder.roots.values()) {
        wanted.place(root);
    }
    if let Some(folder) = folders.iter().find(|folder| folder.index_id == index) {
        let saved = (folder.record.iter())
            .flat_map(|record| &record.exclusions)
            .map(|exclusion| &exclusion.at);
        for at in saved.chain(&folder.retired).chain(exclusions) {
            if let Some(root) = folder.roots.get(&at.source_root_id) {
                wanted.below(root, &at.path);
            }
        }
    }
    Ok(wanted)
}

/// Replace the whole record of one folder. Turning a folder off, or saving it
/// while it is off, asks nothing about its directories: the owner has to be able
/// to withhold a folder whose drive does not answer.
pub(super) fn set(
    db: &Connection,
    index: IndexId,
    expected: Option<CatalogRevision>,
    enabled: bool,
    exclusions: &[Location],
    disk: Disk<'_>,
) -> Result<()> {
    let id = index.to_string();
    let current = optional(db, index)?;
    ensure!(
        current.as_ref().map(|record| record.revision) == expected,
        "agent availability review is stale"
    );
    let mut roots = Vec::new();
    let mut stored = BTreeMap::new();
    if enabled {
        let mut places = BTreeMap::new();
        for source in sources(db, &id)? {
            let Registered::At(path) = registered(db, index, source)? else {
                anyhow::bail!("index source metadata unavailable");
            };
            let path = PathBuf::from(path);
            let witness = disk
                .witness(&path)?
                .ok_or(AvailabilityRefused::Root(source))?;
            roots.push((source, witness));
            places.insert(source, path);
        }
        // Each exclusion is stored as the system spells it, with its witness.
        for at in exclusions {
            let found = match places.get(&at.source_root_id) {
                Some(root) => disk.located(root, &at.path)?,
                None => None,
            };
            let Some((path, witness)) = found else {
                anyhow::bail!(AvailabilityRefused::Missing(at.clone()));
            };
            // Two spellings of one directory.
            ensure!(
                stored
                    .insert(Location { path, ..at.clone() }, Some(witness))
                    .is_none(),
                AvailabilityRefused::Exclusions
            );
        }
        retire(db, index, current.as_ref(), &places, &stored, disk)?;
    } else {
        // Each exclusion is stored as it was given. One that the record already
        // has keeps its witness.
        for at in exclusions {
            let saved = (current.iter())
                .flat_map(|record| &record.exclusions)
                .find(|exclusion| exclusion.at == *at);
            stored.insert(at.clone(), saved.and_then(|exclusion| exclusion.witness));
        }
        keep_dropped(db, index, current.as_ref(), &stored)?;
    }
    let revision = expected.map_or(Ok(CatalogRevision::INITIAL), CatalogRevision::next)?;
    db.execute(
        "INSERT INTO agent_availability VALUES(?1,?2,?3,NULL) ON CONFLICT(index_id) DO UPDATE SET enabled=excluded.enabled,revision=excluded.revision,review=NULL",
        params![id, enabled, i64::try_from(revision.get())?],
    )?;
    for table in ["agent_availability_roots", "agent_availability_exclusions"] {
        db.execute(&format!("DELETE FROM {table} WHERE index_id=?1"), [&id])?;
    }
    for (source, witness) in roots {
        db.execute(
            "INSERT INTO agent_availability_roots VALUES(?1,?2,?3)",
            params![id, source.to_string(), witness.to_string()],
        )?;
    }
    for (at, witness) in &stored {
        db.execute(
            "INSERT INTO agent_availability_exclusions VALUES(?1,?2,?3,?4,?5)",
            params![
                id,
                RuleId::agent_exclusion(at).to_string(),
                at.source_root_id.to_string(),
                at.path,
                witness.map(|witness| witness.to_string())
            ],
        )?;
    }
    Ok(())
}

/// The earlier spellings of one folder's exclusions that still deny.
fn retired(db: &Connection, index: IndexId) -> Result<Vec<Location>> {
    db.prepare("SELECT DISTINCT source_id,path FROM agent_availability_retired WHERE index_id=?1 ORDER BY source_id,path")?
        .query_map([index.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .map(|row| {
            let (root, path) = row?;
            Ok(Location {
                index_id: index,
                source_root_id: root.parse()?,
                path,
            })
        })
        .collect()
}

/// An exclusion that the owner drops while the folder is off, or by turning it
/// off, can be one that the same save names in another spelling. That cannot be
/// told without its directory, so its spelling is kept as an earlier one, and
/// the next save that turns the folder on decides with [`retire`]. Until then the
/// whole folder is withheld, also from every folder that shares a directory with
/// it, so the folder alone holds its earlier spellings, and none is released.
/// An exclusion without a witness was never in force.
fn keep_dropped(
    db: &Connection,
    index: IndexId,
    current: Option<&AgentAvailability>,
    stored: &BTreeMap<Location, Option<RootWitness>>,
) -> Result<()> {
    let mut held: BTreeSet<_> = retired(db, index)?.into_iter().collect();
    held.extend(
        (current.iter())
            .flat_map(|record| &record.exclusions)
            // The root itself has no spelling that a publication carries.
            .filter(|exclusion| exclusion.witness.is_some() && !exclusion.at.path.is_empty())
            .map(|exclusion| exclusion.at.clone())
            .filter(|at| !stored.contains_key(at)),
    );
    db.execute(
        "DELETE FROM agent_availability_retired WHERE index_id=?1",
        [index.to_string()],
    )?;
    for at in &held {
        hold(db, index, at, index)?;
    }
    Ok(())
}

fn hold(db: &Connection, index: IndexId, at: &Location, holder: IndexId) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO agent_availability_retired VALUES(?1,?2,?3,?4,NULL)",
        params![
            index.to_string(),
            at.source_root_id.to_string(),
            at.path,
            holder.to_string()
        ],
    )?;
    Ok(())
}

/// An exclusion that the owner saves again in the spelling that the system
/// gives it now keeps denying its earlier spelling, because a publication can
/// still carry that spelling. The earlier spelling is held for every
/// registration that may publish it: the folder, and every folder whose roots
/// overlap the root, or cannot be proved apart from it. An earlier spelling of
/// an exclusion that the owner drops goes with it.
///
/// This is a save that turns the folder on or keeps it on. While the folder was
/// off, only the folder itself held its earlier spellings.
fn retire(
    db: &Connection,
    index: IndexId,
    current: Option<&AgentAvailability>,
    places: &BTreeMap<SourceRootId, PathBuf>,
    stored: &BTreeMap<Location, Option<RootWitness>>,
    disk: Disk<'_>,
) -> Result<()> {
    // Whether the directory that a spelling names now is excluded.
    let kept = |at: &Location| -> Result<bool> {
        let found = match places.get(&at.source_root_id) {
            Some(root) => disk.located(root, &at.path)?,
            None => None,
        };
        Ok(found.is_some_and(|(path, _)| stored.contains_key(&Location { path, ..at.clone() })))
    };
    let was_off = current.is_some_and(|record| !record.enabled);
    let mut earlier = Vec::new();
    for at in retired(db, index)? {
        if stored.contains_key(&at) || !kept(&at)? {
            db.execute(
                "DELETE FROM agent_availability_retired WHERE index_id=?1 AND source_id=?2 AND path=?3",
                params![index.to_string(), at.source_root_id.to_string(), at.path],
            )?;
        } else if was_off {
            earlier.push(at);
        }
    }
    for exclusion in current.iter().flat_map(|record| &record.exclusions) {
        if !stored.contains_key(&exclusion.at) && kept(&exclusion.at)? {
            earlier.push(exclusion.at.clone());
        }
    }
    if earlier.is_empty() {
        return Ok(());
    }
    let all = folders(db)?;
    let roots = roots_of(&all);
    let folder_of: BTreeMap<_, _> = all
        .iter()
        .flat_map(|folder| folder.roots.keys().map(|root| (*root, folder.index_id)))
        .collect();
    let relations = disk.relations(&roots)?;
    let pairs: Vec<_> = relations
        .overlaps
        .iter()
        .map(|overlap| (overlap.outer, overlap.inner))
        .chain(relations.unproven)
        .collect();
    for at in earlier {
        let mut holders = BTreeSet::from([index]);
        for (a, b) in &pairs {
            for (this, other) in [(a, b), (b, a)] {
                if *this == at.source_root_id {
                    holders.extend(folder_of.get(other));
                }
            }
        }
        for holder in holders {
            hold(db, index, &at, holder)?;
        }
    }
    Ok(())
}

/// Whether `holder` holds an earlier spelling of an exclusion.
pub(super) fn holds_retired(db: &Connection, holder: IndexId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_availability_retired WHERE holder=?1)",
        [holder.to_string()],
        |row| row.get(0),
    )?)
}

/// What [`release_retired`] wrote.
#[derive(Default)]
pub(super) struct Released {
    /// A held spelling was released, so the limit changed.
    pub released: bool,
    /// A baseline was recorded, which changes nothing that is read.
    pub observed: bool,
}

/// After a publication of `holder`: an earlier spelling stops denying for it
/// once a publication completed after the spelling retired, and that
/// publication has no file under the spelling where `holder` would carry it.
/// The first publication observed after the retirement only becomes the
/// baseline, so the release waits for a later one. Whatever cannot be read or
/// placed now keeps the spelling. The spelling stops denying when its last
/// holder releases it. Nothing is released while the folder of the exclusion is
/// off, because the others that may publish the spelling are not recorded then.
pub(super) fn release_retired(db: &Connection, holder: IndexId) -> Result<Released> {
    if !holds_retired(db, holder)? {
        return Ok(Released::default());
    }
    let Some(read) = publication(db, holder) else {
        return Ok(Released::default());
    };
    let Ok(token) = read.token() else {
        return Ok(Released::default());
    };
    let token = airk_core::identity::RevisionToken {
        incarnation: token.incarnation,
        generation: token.sequence,
        revision: token.digest,
    }
    .to_string();
    release_observed(db, holder, &token, &mut |prefix| {
        read.lookup_paths(crate::current::postings::Lookup::Files, prefix, None, 1)
            .ok()
            .map(|page| !page.paths.is_empty())
    })
}

/// [`release_retired`] for one observed publication: its token, and whether
/// it has a file whose indexed path starts with a prefix (`None` when that
/// cannot be read).
pub(super) fn release_observed(
    db: &Connection,
    holder: IndexId,
    token: &str,
    below: &mut dyn FnMut(&str) -> Option<bool>,
) -> Result<Released> {
    let mut done = Released::default();
    let rows = db
        .prepare("SELECT r.index_id,r.source_id,r.path,r.baseline FROM agent_availability_retired r JOIN agent_availability a ON a.index_id=r.index_id AND a.enabled=1 WHERE r.holder=?1 ORDER BY r.index_id,r.source_id,r.path")?
        .query_map([holder.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (owner, root, path, baseline) in rows {
        let key = params![owner, root, path, holder.to_string()];
        match baseline {
            None => {
                db.execute("UPDATE agent_availability_retired SET baseline=?5 WHERE index_id=?1 AND source_id=?2 AND path=?3 AND holder=?4", params![owner, root, path, holder.to_string(), token])?;
                done.observed = true;
                continue;
            }
            Some(baseline) if baseline == *token => continue,
            Some(_) => {}
        }
        let at = Location {
            index_id: owner.parse()?,
            source_root_id: root.parse()?,
            path: path.clone(),
        };
        let Some(carried) = carried(db, &at, holder)? else {
            continue;
        };
        if carried
            .iter()
            .all(|at| publishes_below(db, at, below) == Some(false))
        {
            db.execute(
                "DELETE FROM agent_availability_retired WHERE index_id=?1 AND source_id=?2 AND path=?3 AND holder=?4",
                key,
            )?;
            done.released = true;
        }
    }
    Ok(done)
}

/// The current publication of a folder, or `None` when there is none or it
/// cannot be read now.
fn publication(
    db: &Connection,
    index: IndexId,
) -> Option<std::sync::Arc<crate::current::CurrentRead>> {
    let (root, data, collection): (String, String, String) = db
        .query_row(
            "SELECT backing_root,data_root,collection FROM index_definitions WHERE id=?1",
            [index.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .ok()?;
    if !Path::new(&data)
        .join("collections-1.4")
        .join(&collection)
        .try_exists()
        .ok()?
    {
        return None;
    }
    super::root_witness::current_read(Path::new(&data), &root, &collection)
        .ok()
        .flatten()
}

/// Where `holder` would publish the directory `at` of another or the same
/// folder: the projection of that one exclusion onto it. `None` when the two
/// folders cannot be placed against each other now. A folder that left the
/// library carries nothing.
fn carried(db: &Connection, at: &Location, holder: IndexId) -> Result<Option<Vec<Location>>> {
    let all = folders(db)?;
    let find = |index: IndexId| all.iter().find(|folder| folder.index_id == index);
    let (Some(owner), Some(other)) = (find(at.index_id), find(holder)) else {
        return Ok(Some(Vec::new()));
    };
    let policy = |folder: &Folder, exclusions: Vec<Location>| FolderPolicy {
        index_id: folder.index_id,
        roots: folder.roots.keys().copied().collect(),
        available: true,
        exclusions,
    };
    let mut policies = vec![policy(owner, vec![at.clone()])];
    if holder != at.index_id {
        policies.push(policy(other, Vec::new()));
    }
    let roots = roots_of(policies.iter().filter_map(|policy| find(policy.index_id)));
    let relations = containment::relations(&roots);
    if !relations.unproven.is_empty() || !relations.ambiguous.is_empty() {
        return Ok(None);
    }
    let projected =
        AvailabilitySnapshot::project(0, &policies, &relations.overlaps, &BTreeSet::new());
    Ok(Some(
        projected
            .denials(holder)
            .iter()
            .filter(|denial| denial.cause == DenialCause::Excluded && denial.folder == at.index_id)
            .map(|denial| denial.at.clone())
            .collect(),
    ))
}

/// Whether the publication has a file below `at`, in every spelling that the
/// folder's indexed paths give its root. `None` when that cannot be read.
fn publishes_below(
    db: &Connection,
    at: &Location,
    below: &mut dyn FnMut(&str) -> Option<bool>,
) -> Option<bool> {
    if at.path.is_empty() {
        // The whole root: its publication names nothing in the earlier spelling.
        return Some(false);
    }
    let primary: bool = db
        .query_row(
            "SELECT owner FROM index_sources WHERE index_id=?1 AND id=?2",
            params![at.index_id.to_string(), at.source_root_id.to_string()],
            |row| row.get(0),
        )
        .ok()?;
    let aliases = db
        .prepare("SELECT alias FROM index_source_aliases WHERE index_id=?1 AND source_id=?2 ORDER BY alias LIMIT 17")
        .ok()?
        .query_map(
            params![at.index_id.to_string(), at.source_root_id.to_string()],
            |row| row.get::<_, String>(0),
        )
        .ok()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .ok()?;
    let mut found = false;
    for prefix in primary
        .then(|| format!("{}/", at.path))
        .into_iter()
        .chain(aliases.iter().map(|alias| format!("@{alias}/{}/", at.path)))
    {
        found |= below(&prefix)?;
    }
    Some(found)
}

fn sources(db: &Connection, index: &str) -> Result<Vec<SourceRootId>> {
    let sources = db
        .prepare("SELECT id FROM index_sources WHERE index_id=?1 AND enabled=1 ORDER BY id")?
        .query_map([index], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(!sources.is_empty(), "index source metadata unavailable");
    sources.iter().map(|id| id.parse()).collect()
}

/// The folder left the library. A folder added again starts off.
pub(super) fn folder_removed(db: &Connection, index: IndexId) -> Result<()> {
    db.execute(
        "DELETE FROM agent_availability WHERE index_id=?1",
        [index.to_string()],
    )?;
    Ok(())
}

/// The reason that is due and not yet stored.
pub(super) fn due_review(db: &Connection, index: IndexId) -> Result<Option<AvailabilityReview>> {
    let folders = folders(db)?;
    let due = folders
        .iter()
        .find(|folder| folder.index_id == index && folder.settled)
        .filter(|folder| {
            folder
                .record
                .as_ref()
                .is_some_and(|record| record.review.is_none())
        });
    match due {
        Some(folder) => folder.review(Disk::Now),
        None => Ok(None),
    }
}

/// Record why the folder needs its owner. Nothing is ever cleared here.
pub(super) fn record_review(db: &Connection, index: IndexId) -> Result<bool> {
    let Some(reason) = due_review(db, index)? else {
        return Ok(false);
    };
    ensure!(
        db.execute("UPDATE agent_availability SET review=?1,revision=revision+1 WHERE index_id=?2 AND enabled=1 AND review IS NULL AND revision<9223372036854775807",params![reason.as_str(),index.to_string()])? == 1,
        "agent availability revision exhausted"
    );
    Ok(true)
}

/// What a reviewed change of one folder does to the effective limit.
pub(super) fn impact(
    db: &Connection,
    index: IndexId,
    before: &AvailabilitySnapshot,
    after: &AvailabilitySnapshot,
) -> Result<AvailabilityImpact> {
    let mut affected = Vec::new();
    let mut defaults = BTreeSet::<ContextId>::new();
    let mut changed = BTreeSet::from([index]);
    for id in db
        .prepare("SELECT id FROM index_definitions WHERE tombstone=0 ORDER BY id")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?
    {
        let folder: IndexId = id.parse()?;
        if folder != index {
            if before.denials(folder) == after.denials(folder) {
                continue;
            }
            affected.push(folder);
            changed.insert(folder);
        }
        for context in db
            .prepare("SELECT context_id FROM context_default_indexes WHERE index_id=?1 ORDER BY context_id")?
            .query_map([&id], |row| row.get::<_, String>(0))?
        {
            defaults.insert(context?.parse()?);
        }
    }
    // The lists below are cut for display. The effect binds all of it, so an
    // apply that observes any other limit than the preview is stale.
    let effect = AvailabilitySnapshot::effect(before, after, &changed, &defaults)?;
    Ok(AvailabilityImpact {
        visible_before: before.folder(index).is_some(),
        visible_after: after.folder(index).is_some(),
        denied: after.denials(index).to_vec(),
        folders: affected,
        defaults: defaults.into_iter().collect(),
        truncated: false,
        effect,
    }
    .bounded())
}

impl ServiceRegistry {
    /// The shared limit on what agents may read. T07 applies it before any
    /// lookup, puts its revision in the scope digest, and compares a second
    /// snapshot before delivery.
    ///
    /// The registered directories decide it as much as the rows do, and one of
    /// them can hang, so this only runs under [`Self::with_look`].
    pub fn agent_availability_snapshot(&self) -> Result<AvailabilitySnapshot> {
        let read = self.read_transaction()?;
        operations::ready(&read)?;
        let nothing = Look::default();
        let look = self.look().unwrap_or(&nothing);
        let snapshot = snapshot(&read, Some(Disk::Seen(look)))?;
        read.commit()?;
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests;

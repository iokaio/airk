// SPDX-License-Identifier: Apache-2.0
//! The folders that exclusions remember, read from the file system and kept in
//! the private record beside the policy (Decision 210).
//!
//! Nothing here asks the file system inside a transaction. A look is made first,
//! and it is saved only if the exclusions and the list are still the ones it was
//! made for.
use super::*;
use airk_core::{
    index_catalog::DenyId,
    remembered_folders::{self as memory, FolderNumber, FolderPlace, RememberedFolder},
    source_policy::{DenyRule, SourcePolicy, SourceRoot},
};
use airk_process::{directory::OpenedDirectory, root_identity::FolderIdentity};
use rusqlite::TransactionBehavior;
use std::{ffi::OsStr, io::ErrorKind, path::Path};

/// Another change of the exclusions or another scan came first, again and again.
const ATTEMPTS: usize = 4;

/// The source folder was restored or replaced, and an excluded folder is not at
/// its path. Nothing tells where it is now, so AIRK does not scan.
#[derive(Debug)]
pub struct ExcludedFolderUnplaced;
impl std::fmt::Display for ExcludedFolderUnplaced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an excluded folder cannot be found in a restored or replaced source folder")
    }
}
impl std::error::Error for ExcludedFolderUnplaced {}

/// What lies at the path of an exclusion that follows its folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtPath {
    Folder(RememberedFolder),
    /// This drive gives the folder nothing lasting to know it by, so the number
    /// only tells whether it is the same one for now.
    NoCreationTime(FolderNumber),
    NotThere,
}

pub fn number(identity: &FolderIdentity) -> FolderNumber {
    FolderNumber::new(identity.file, identity.created.unix_ns())
}

/// The identity that a saved number stands for, on the device where its source
/// folder is now.
pub fn identity_of(entry: &RememberedFolder, number: &FolderNumber, device: u64) -> FolderIdentity {
    FolderIdentity {
        volume: entry.volume.unwrap_or(device),
        file: number.file(),
        created: number.created_unix_ns.into(),
    }
}

/// An entry for the folder `folder` of the exclusion `rule_id` in `source`.
pub fn entry(
    rule_id: DenyId,
    source: &FolderIdentity,
    folder: &FolderIdentity,
) -> RememberedFolder {
    RememberedFolder {
        rule_id,
        volume: cfg!(windows).then_some(source.volume),
        source: number(source),
        folder: number(folder),
        place: FolderPlace::AtPath,
    }
}

fn root_of<'a>(policy: &'a SourcePolicy, rule: &DenyRule) -> Result<&'a SourceRoot> {
    policy
        .roots
        .iter()
        .find(|root| root.id == rule.source_root_id)
        .context("an exclusion has no source folder")
}

/// The folder at `path` below `root`, opened without following a link. `None`
/// if nothing, a file or a link lies there. An error means that it is not known.
fn folder_at(root: &OpenedDirectory, at: &Path, path: &str) -> Result<Option<FolderIdentity>> {
    let mut held = root.clone();
    let mut at = at.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        at.push(part);
        held = match held.open_child(OsStr::new(part)) {
            Ok(child) => child,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return match std::fs::symlink_metadata(&at) {
                    Ok(found) if !found.is_dir() || is_link(&found) => Ok(None),
                    Err(gone) if gone.kind() == ErrorKind::NotFound => Ok(None),
                    // The user may exclude a folder just because it cannot be
                    // read. Its identity needs no right to list it.
                    Ok(_)
                        if parts.peek().is_none()
                            && error.kind() == ErrorKind::PermissionDenied =>
                    {
                        FolderIdentity::of(&at)
                    }
                    _ => Err(error.into()),
                };
            }
        };
    }
    FolderIdentity::of_opened(held.as_file()).map(Some)
}

fn is_link(found: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        found.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    found.file_type().is_symlink()
}

fn open_source(root: &SourceRoot) -> Result<(OpenedDirectory, FolderIdentity)> {
    let held = OpenedDirectory::open(Path::new(&root.canonical_path))
        .context("open the source folder of an exclusion")?;
    let identity = FolderIdentity::of_opened(held.as_file())?;
    Ok((held, identity))
}

fn look_at(
    held: &OpenedDirectory,
    root: &SourceRoot,
    source: &FolderIdentity,
    rule: &DenyRule,
) -> Result<AtPath> {
    Ok(
        match folder_at(held, Path::new(&root.canonical_path), &rule.path)? {
            None => AtPath::NotThere,
            Some(folder) if !folder.lasts() || folder.volume != source.volume => {
                AtPath::NoCreationTime(number(&folder))
            }
            Some(folder) => AtPath::Folder(entry(rule.rule_id, source, &folder)),
        },
    )
}

/// What lies now at the path of one exclusion.
pub fn at_path(policy: &SourcePolicy, rule: &DenyRule) -> Result<AtPath> {
    let root = root_of(policy, rule)?;
    let (held, source) = open_source(root)?;
    look_at(&held, root, &source, rule)
}

/// How the list stands against the folders as they are now.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Looked {
    pub list: Vec<RememberedFolder>,
    /// Folders at the path of these exclusions are covered by the path only.
    pub untracked: Vec<DenyId>,
    /// See [`ExcludedFolderUnplaced`].
    pub unplaced: Vec<DenyId>,
}

enum Standing {
    /// AIRK would know the folder again, or nothing lies at the path.
    Followed,
    Untracked,
    Unplaced,
}

/// What lies at the path of `rule` now, and what that means for its folders in
/// `list`, which starts as `saved`.
fn settle(
    held: &OpenedDirectory,
    root: &SourceRoot,
    source: &FolderIdentity,
    rule: &DenyRule,
    saved: &[RememberedFolder],
    list: &mut Vec<RememberedFolder>,
) -> Result<(AtPath, Standing)> {
    let found = look_at(held, root, source, rule)?;
    let mut unplaced = false;
    for old in saved.iter().filter(|entry| entry.rule_id == rule.rule_id) {
        if identity_of(old, &old.source, source.volume).is_still(source)? {
            continue;
        }
        // Another source folder is at this path now, so the numbers of the old
        // one say nothing about it.
        match (&old.place, &found) {
            (FolderPlace::Gone, _) | (FolderPlace::AtPath, AtPath::Folder(_)) => {
                list.retain(|entry| !entry.same_folder(old));
            }
            _ => unplaced = true,
        }
    }
    let standing = match &found {
        _ if unplaced => Standing::Unplaced,
        AtPath::Folder(now) if memory::remember(list, now.clone()) => Standing::Followed,
        AtPath::Folder(_) | AtPath::NoCreationTime(_) => Standing::Untracked,
        AtPath::NotThere => Standing::Followed,
    };
    Ok((found, standing))
}

/// Look at the path of every exclusion that follows its folder. It adds a folder
/// that is new at its path. It never drops one that may still exist.
pub fn look(policy: &SourcePolicy, saved: &[RememberedFolder]) -> Result<Looked> {
    let mut looked = Looked {
        list: saved.to_vec(),
        ..Looked::default()
    };
    for root in &policy.roots {
        let rules: Vec<_> = policy
            .denies
            .iter()
            .filter(|rule| rule.source_root_id == root.id && memory::follows(rule))
            .collect();
        if rules.is_empty() {
            continue;
        }
        let (held, source) = open_source(root)?;
        for rule in rules {
            match settle(&held, root, &source, rule, saved, &mut looked.list)?.1 {
                Standing::Followed => (),
                Standing::Untracked => looked.untracked.push(rule.rule_id),
                Standing::Unplaced => looked.unplaced.push(rule.rule_id),
            }
        }
    }
    Ok(looked)
}

/// What the owner is told about the folder of one exclusion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Became {
    /// It lies here now, relative to its source folder.
    Renamed(String),
    /// It moved together with an excluded folder around it.
    MovedAlong,
    Untracked,
    Unplaced,
}

/// What became of the excluded folders of one source folder, by the paths of
/// their exclusions. Each answer is true now, whatever the last scan found.
/// `false` if not every exclusion could be judged while `waits` held.
pub fn became(
    policy: &SourcePolicy,
    root: &SourceRoot,
    saved: &[RememberedFolder],
    waits: &dyn Fn() -> bool,
) -> (Vec<(String, Became)>, bool) {
    let mut rules: Vec<_> = policy
        .denies
        .iter()
        .filter(|rule| rule.source_root_id == root.id && memory::follows(rule))
        .collect();
    // An outer folder comes before the ones in it.
    rules.sort_by(|one, two| one.path.cmp(&two.path));
    let mut told = Vec::new();
    if rules.is_empty() {
        return (told, true);
    }
    let Some((held, source)) = waits().then(|| open_source(root).ok()).flatten() else {
        return (told, false);
    };
    let mut complete = true;
    let mut moved: Vec<(&str, String)> = Vec::new();
    for rule in rules {
        if !waits() {
            return (told, false);
        }
        let mut list = saved.to_vec();
        let Ok((found, standing)) = settle(&held, root, &source, rule, saved, &mut list) else {
            complete = false;
            continue;
        };
        match standing {
            Standing::Followed => (),
            Standing::Untracked => told.push((rule.path.clone(), Became::Untracked)),
            Standing::Unplaced => {
                told.push((rule.path.clone(), Became::Unplaced));
                continue;
            }
        }
        for entry in saved.iter().filter(|entry| entry.rule_id == rule.rule_id) {
            if matches!(&found, AtPath::Folder(now) if now.same_folder(entry)) {
                continue;
            }
            let is_at = |path: &str| -> Result<bool> {
                Ok(
                    match folder_at(&held, Path::new(&root.canonical_path), path)? {
                        Some(folder) => {
                            identity_of(entry, &entry.folder, source.volume).is_still(&folder)?
                        }
                        None => false,
                    },
                )
            };
            let along = moved.iter().find_map(|(from, to)| {
                let rest = rule.path.strip_prefix(from)?;
                rest.starts_with('/').then(|| format!("{to}{rest}"))
            });
            if let Some(path) = along {
                match is_at(&path) {
                    Ok(true) => {
                        told.push((rule.path.clone(), Became::MovedAlong));
                        continue;
                    }
                    Ok(false) => (),
                    Err(_) => complete = false,
                }
            }
            if let FolderPlace::Moved(Some(path)) = &entry.place {
                match is_at(path) {
                    Ok(true) => {
                        told.push((rule.path.clone(), Became::Renamed(path.clone())));
                        moved.push((&rule.path, path.clone()));
                    }
                    Ok(false) => (),
                    Err(_) => complete = false,
                }
            }
        }
    }
    (told, complete)
}

/// Where a scan met the remembered folders.
#[derive(Clone, Debug, Default)]
pub struct FoldersMet {
    pub policy: Option<Sha256Digest>,
    /// The list that the scan ran with.
    pub list: Vec<RememberedFolder>,
    /// The path in the source folder at which each of them was met, if it was.
    pub places: Vec<Option<String>>,
    /// The scan looked at the whole index and withheld no branch.
    pub complete: bool,
}

/// What an exclusion that is being accepted names, in the transaction that accepts
/// it. `seen` was read before, see [`at_path`].
pub(super) fn keep_new_folders(
    db: &Connection,
    index: IndexId,
    seen: &[(DenyId, AtPath)],
) -> Result<()> {
    if seen.is_empty() {
        return Ok(());
    }
    let Some(mut current) = super::policy::snapshot(db, index)? else {
        return Ok(());
    };
    let mut next = current.remembered.clone();
    for (rule_id, found) in seen {
        let AtPath::Folder(folder) = found else {
            continue;
        };
        if current
            .policy
            .denies
            .iter()
            .any(|rule| rule.rule_id == *rule_id)
        {
            // The first folder of a new exclusion always has room of its own
            // rule. Without room in the whole list the owner's note says so.
            let _ = memory::remember(&mut next, folder.clone());
        }
    }
    if next != current.remembered {
        current.remembered = next;
        super::policy::write_snapshot(db, &current)?;
    }
    Ok(())
}

/// Whether another exclusion covers the path of `rule` too.
fn covered(policy: &SourcePolicy, rule: &DenyRule) -> bool {
    policy.denies.iter().any(|other| {
        other.rule_id != rule.rule_id
            && other.source_root_id == rule.source_root_id
            && other.kind == airk_core::index_catalog::PathScope::Subtree
            && rule
                .path
                .strip_prefix(other.path.as_str())
                .is_some_and(|rest| other.path.is_empty() || rest.starts_with('/'))
    })
}

/// Save where a scan met the folders. Nothing is saved if the exclusions or the
/// list are no longer the ones that the scan ran with.
fn save_places(db: &Connection, project: ProjectBinding, met: &FoldersMet) -> Result<()> {
    let Some(digest) = met.policy else {
        return Ok(());
    };
    let index: Option<String> = db
        .query_row(
            "SELECT id FROM index_definitions WHERE active_registration=?1 AND tombstone=0 AND policy_digest=?2",
            params![project.to_string(), digest.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(index) = index else {
        return Ok(());
    };
    let Some(mut current) = super::policy::snapshot(db, index.parse()?)? else {
        return Ok(());
    };
    if current.remembered != met.list {
        return Ok(());
    }
    let mut next = current.remembered.clone();
    for (entry, place) in next.iter_mut().zip(&met.places) {
        let rule = current
            .policy
            .denies
            .iter()
            .find(|rule| rule.rule_id == entry.rule_id)
            .context("a remembered folder has no exclusion")?;
        entry.place = match place {
            Some(path) if *path == rule.path => FolderPlace::AtPath,
            Some(path) => FolderPlace::Moved(
                airk_core::index_catalog::relative_path(path, false)
                    .is_ok()
                    .then(|| path.clone()),
            ),
            // A scan does not look for it below another exclusion.
            None if met.complete && !covered(&current.policy, rule) => FolderPlace::Gone,
            None => continue,
        };
    }
    ensure!(
        memory::fit(&mut next),
        "remembered folders exceed their size"
    );
    if next != current.remembered {
        current.remembered = next;
        super::policy::write_snapshot(db, &current)?;
    }
    Ok(())
}

impl ServiceRegistry {
    /// What the exclusions name that are accepted next, as their review saw it. The
    /// next change or reservation takes it. See [`at_path`].
    pub fn see_new_folders(&mut self, folders: Vec<(DenyId, AtPath)>) {
        self.new_folders = folders;
    }

    fn remembered_for(
        &self,
        project: ProjectBinding,
    ) -> Result<Option<(IndexId, airk_core::catalog_policy::PolicySnapshot)>> {
        let read = self.read_transaction()?;
        if !super::admitted(&read)? {
            return Ok(None);
        }
        let index: Option<String> = read
            .query_row(
                "SELECT id FROM index_definitions WHERE active_registration=?1 AND tombstone=0",
                [project.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(index) = index else {
            return Ok(None);
        };
        let index = index.parse()?;
        Ok(super::policy::snapshot(&read, index)?.map(|saved| (index, saved)))
    }

    /// The remembered folders of this index, after a look at the paths of its
    /// exclusions. What the look adds is saved before this returns, so a scan
    /// never knows more than the record.
    pub fn remember_folders(
        &mut self,
        project: ProjectBinding,
    ) -> Result<(Option<Sha256Digest>, Vec<RememberedFolder>)> {
        for _ in 0..ATTEMPTS {
            let Some((index, saved)) = self.remembered_for(project)? else {
                return Ok((None, Vec::new()));
            };
            let digest = saved.policy.identity()?;
            let looked = look(&saved.policy, &saved.remembered)?;
            ensure!(looked.unplaced.is_empty(), ExcludedFolderUnplaced);
            if self.replace_remembered(index, digest, &saved.remembered, &looked.list)? {
                return Ok((Some(digest), looked.list));
            }
        }
        anyhow::bail!("the exclusions changed while their folders were read")
    }

    /// A scan met a new folder at the path of an exclusion. It is saved before
    /// the scan goes on. `None` means that the exclusion covers it by its path
    /// only, because the list is full.
    pub fn remember_met(
        &mut self,
        project: ProjectBinding,
        policy: Sha256Digest,
        folder: &RememberedFolder,
    ) -> Result<Option<Vec<RememberedFolder>>> {
        for _ in 0..ATTEMPTS {
            let (index, saved) = self
                .remembered_for(project)?
                .context("the exclusions of a scan are gone")?;
            ensure!(
                saved.policy.identity()? == policy,
                "the exclusions changed during a scan"
            );
            let mut next = saved.remembered.clone();
            if !memory::remember(&mut next, folder.clone()) {
                return Ok(None);
            }
            if self.replace_remembered(index, policy, &saved.remembered, &next)? {
                return Ok(Some(next));
            }
        }
        anyhow::bail!("the exclusions changed while a scan ran")
    }

    /// Save where a scan met the folders, before the scan counts as completed.
    pub fn record_folders_met(&mut self, project: ProjectBinding, met: &FoldersMet) -> Result<()> {
        if met.list.is_empty() {
            return Ok(());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        save_places(&tx, project, met)?;
        tx.commit()?;
        Ok(())
    }

    /// The remembered folders of this index as they are saved. It asks no disk.
    pub fn remembered_folders(&self, project: ProjectBinding) -> Result<Vec<RememberedFolder>> {
        Ok(self
            .remembered_for(project)?
            .map(|(_, saved)| saved.remembered)
            .unwrap_or_default())
    }

    /// Save `next` if the exclusions and the list are still the ones it was made
    /// for. `false` means that someone else was first.
    fn replace_remembered(
        &mut self,
        index: IndexId,
        policy: Sha256Digest,
        before: &[RememberedFolder],
        next: &[RememberedFolder],
    ) -> Result<bool> {
        if before == next {
            return Ok(true);
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(mut current) = super::policy::snapshot(&tx, index)? else {
            return Ok(false);
        };
        if current.policy.identity()? != policy || current.remembered != before {
            return Ok(false);
        }
        current.remembered = next.to_vec();
        super::policy::write_snapshot(&tx, &current)?;
        tx.commit()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;

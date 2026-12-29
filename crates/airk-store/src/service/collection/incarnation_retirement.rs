// SPDX-License-Identifier: Apache-2.0
//! Bounded retirement of the logical collection's earlier selections.
use super::*;
use purge::held::{HeldDirectories, reached};

const TAKEOVER_LIMIT: usize = MAX_RETIRED - 2;
const FILE_LIMIT: usize = 4096;
const OWNER_FILE: &str = "current-owner.json";
const DATABASE_FILE: &str = crate::index::DATABASE_FILE;

/// A durable retirement entry was released without deleting its remaining files.
#[derive(Debug)]
pub struct PreservedRetirementCopy;

impl std::fmt::Display for PreservedRetirementCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("retirement left an earlier index copy on disk")
    }
}
impl std::error::Error for PreservedRetirementCopy {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetirementTurn {
    Maintenance,
    Rebuild,
    ReviewedCleanup,
}

enum CopyResult {
    Removed,
    MoreFiles,
    Unproved(anyhow::Error),
}

enum RetirementProof {
    Owned(PathBuf),
    NoOwner,
    Unproved,
}

impl Collection {
    /// A live reader or an unremovable leaf defers only its own incarnation.
    pub fn retire(&self) -> Result<RetirementReport> {
        let _lease = acquire_file(&self.directory, "replacement.lock")?;
        self.admit_unlisted_retirements()?;
        self.retire_turn(RetirementTurn::Maintenance)
    }

    fn admit_unlisted_retirements(&self) -> Result<()> {
        let mut manifest = {
            let _selection = shared_manifest_lock(&self.directory)?;
            self.manifest()?
        };
        if manifest.last_rebuild.is_none()
            || manifest.retired.is_empty()
            || manifest.retired.len() >= TAKEOVER_LIMIT
        {
            return Ok(());
        }
        let previous = digest(&manifest)?;
        let count = manifest.retired.len();
        let incarnations = self.directory.join("incarnations");
        ensure!(
            plain(&incarnations)?.is_dir(),
            "invalid service incarnations directory"
        );
        for entry in fs::read_dir(incarnations)? {
            let entry = entry?;
            let Some(slot) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<Incarnation>().ok())
            else {
                continue;
            };
            let path = entry.path();
            if slot == manifest.active
                || manifest.retired.iter().any(|old| old.slot == slot)
                || !plain(&path).is_ok_and(|metadata| metadata.is_dir())
                || !crate::reset::retired_vector_assets(&path).is_ok_and(|assets| assets.is_empty())
            {
                continue;
            }

            // A valid database proves an unlisted copy. Its inventory must
            // also be wholly recognizable before it takes a retirement place.
            let store = self.context_store(path.clone())?;
            if store
                .current_scope(&self.owner.root, &self.owner.collection)
                .is_ok_and(|scope| scope.is_some_and(|scope| scope.incarnation == slot))
                && retirement_inventory_inner(&path, true, |_, _| Ok(())).is_ok()
            {
                manifest.retired.push(Retired {
                    slot,
                    incarnation: Some(slot),
                });
                if manifest.retired.len() == TAKEOVER_LIMIT {
                    break;
                }
            }
        }
        if manifest.retired.len() != count {
            let _selection = manifest_lock(&self.directory)?;
            ensure!(
                digest(&self.manifest()?)? == previous,
                "retirement selection changed"
            );
            write(self, "active.json", &manifest)?;
        }
        Ok(())
    }

    /// The durable reviewed cleanup owns its approved target list.
    pub(super) fn retire_locked(&self) -> Result<RetirementReport> {
        self.retire_turn(RetirementTurn::ReviewedCleanup)
    }

    pub(super) fn make_retirement_room(&self) -> Result<RetirementReport> {
        self.retire_turn(RetirementTurn::Rebuild)
    }

    fn retire_turn(&self, turn: RetirementTurn) -> Result<RetirementReport> {
        let make_room = turn == RetirementTurn::Rebuild;
        let snapshot = {
            let _lock = shared_manifest_lock(&self.directory)?;
            self.manifest()?
        };
        let disposable = self.disposable_retired_slots(&snapshot);
        let mut report = RetirementReport {
            pending: disposable.len(),
            ..Default::default()
        };
        let mut permanent = None;
        for retired in disposable {
            let directory = self.slot(retired.slot);
            match self.retire_copy(retired, &directory, &mut report) {
                Ok(CopyResult::Removed) => {
                    self.forget_retired_copy(retired.slot, &mut report)?;
                    report.removed_directories += 1;
                    return Ok(report);
                }
                Ok(CopyResult::MoreFiles) => break,
                Ok(CopyResult::Unproved(error)) if turn == RetirementTurn::ReviewedCleanup => {
                    return Err(
                        error.context(format!("retire earlier index copy {}", directory.display()))
                    );
                }
                Ok(CopyResult::Unproved(error)) => {
                    self.forget_retired_copy(retired.slot, &mut report)?;
                    log_preserved_copy(error, &directory);
                    if make_room {
                        return Ok(report);
                    }
                }
                Err(error)
                    if make_room && permanent.is_none() && error.is::<UnmanagedInventory>() =>
                {
                    permanent = Some((retired.slot, directory, error));
                }
                Err(error) if turn == RetirementTurn::ReviewedCleanup => {
                    if error.is::<crate::current::CurrentGateContention>() {
                        return Ok(report);
                    }
                    return Err(
                        error.context(format!("retire earlier index copy {}", directory.display()))
                    );
                }
                Err(_) => {}
            }
            if report.removed_files as usize == FILE_LIMIT {
                break;
            }
        }
        // A verified but unmanageable copy keeps its receipt during normal
        // turns. Under capacity pressure preserve its files and release that
        // place only if no other copy could make room.
        if make_room && let Some((slot, path, error)) = permanent {
            self.forget_retired_copy(slot, &mut report)?;
            log_preserved_copy(error, &path);
        }
        Ok(report)
    }

    fn forget_retired_copy(&self, slot: Incarnation, report: &mut RetirementReport) -> Result<()> {
        let _lock = manifest_lock(&self.directory)?;
        let mut manifest = self.manifest()?;
        ensure!(manifest.active != slot, "active retirement target");
        manifest.retired.retain(|entry| entry.slot != slot);
        write(self, "active.json", &manifest)?;
        report.pending = self.disposable_retired_slots(&manifest).len();
        Ok(())
    }

    fn retire_copy(
        &self,
        retired: &Retired,
        directory: &Path,
        report: &mut RetirementReport,
    ) -> Result<CopyResult> {
        if !crate::store_fs::exists(directory)? {
            return Ok(CopyResult::Removed);
        }
        let store = self.context_store(directory.to_path_buf())?;
        let writer = store.lock()?;
        if !crate::store_fs::exists(directory)? {
            return Ok(CopyResult::Removed);
        }
        let gate = Gate::exclusive(&store, &writer)?;
        let mut held = HeldDirectories::open_collection(&self.directory)?
            .context("retirement collection disappeared")?;
        held.hold(&self.directory.join("incarnations"))?;
        held.hold(directory)?;
        held.check()?;
        // Validate the leaves SQLite can open before the proof touches them.
        for name in [
            OWNER_FILE,
            DATABASE_FILE,
            "index.sqlite3-wal",
            "index.sqlite3-shm",
            "index.sqlite3-journal",
        ] {
            let path = directory.join(name);
            if crate::store_fs::exists(&path)? {
                ensure!(
                    plain(&path).map_err(retirement_inventory_error)?.is_file(),
                    UnmanagedInventory
                );
            }
        }
        let proof = self.retirement_proof(retired, &store, &gate)?;
        // Opening SQLite can create its sidecars. Record the files afterwards
        // so the same deletion turn still observes them.
        let (files, mut directories) = retirement_inventory_of(directory, |path, is_directory| {
            if !is_directory {
                held.found(path)?;
            } else if path != directory {
                held.hold(path)?;
            }
            Ok(())
        })
        .map_err(retirement_inventory_error)?;
        held.check()?;
        let proof = match proof {
            RetirementProof::Owned(file) => Some(file),
            RetirementProof::NoOwner
                if settings_or_empty(&store, &self.owner.root, &files, &directories) =>
            {
                None
            }
            _ => {
                return Ok(CopyResult::Unproved(anyhow::anyhow!(
                    "retired slot no longer proves index ownership"
                )));
            }
        };

        for file in files.iter().filter(|file| proof.as_ref() != Some(*file)) {
            if report.removed_files as usize == FILE_LIMIT {
                return Ok(CopyResult::MoreFiles);
            }
            held.remove_file(file)?;
            report.removed_files += 1;
            reached("retirement file removed", file)?;
        }
        if files.len() > FILE_LIMIT
            || (proof.is_some() && report.removed_files as usize == FILE_LIMIT)
        {
            return Ok(CopyResult::MoreFiles);
        }

        let quota = Quota::for_store(&store)?;
        let incarnation = retired.incarnation.unwrap_or(retired.slot);
        for grant in quota.current_grants(&writer)? {
            if grant.scope().incarnation == incarnation {
                grant.release(&writer)?;
                reached("retirement grant released", directory)?;
            }
        }
        for path in &directories {
            held.sync(path)?;
        }
        directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        for path in directories
            .iter()
            .filter(|path| path.as_path() != directory)
        {
            held.remove_directory(path)?;
            reached("retirement subdirectory removed", path)?;
        }
        if let Some(proof) = proof {
            held.remove_file(&proof)?;
            report.removed_files += 1;
            reached("retirement proof removed", &proof)?;
        }
        held.remove_directory(directory)?;
        reached("retirement directory removed", directory)?;
        Ok(CopyResult::Removed)
    }

    /// For a listed slot, its validated owner header outlives an unreadable
    /// database. A readable database must still agree with the exact receipt.
    /// An empty slot can be the last step of an interrupted removal.
    fn retirement_proof(
        &self,
        retired: &Retired,
        store: &FileStore,
        gate: &Gate,
    ) -> Result<RetirementProof> {
        let owns = |scope: &crate::current::CurrentScope| {
            scope.root == self.owner.root
                && scope.collection == self.owner.collection
                && scope.incarnation == retired.incarnation.unwrap_or(retired.slot)
        };
        let header = match store.current_owned_scope_under_gate(gate) {
            Ok(header) => header,
            Err(error) if error.chain().all(|cause| !cause.is::<std::io::Error>()) => {
                return Ok(RetirementProof::Unproved);
            }
            Err(error) => return Err(error),
        };
        if header.as_ref().is_some_and(|header| !owns(header)) {
            return Ok(RetirementProof::Unproved);
        }
        let database = store.directory().join(DATABASE_FILE);
        let empty_database = plain(&database).is_ok_and(|metadata| metadata.len() == 0);
        match crate::current::plain::scope_at(
            store.directory(),
            &self.owner.root,
            &self.owner.collection,
        ) {
            Ok(Some(scope)) if owns(&scope) => {
                let proof = if header.is_some() {
                    store.directory().join(OWNER_FILE)
                } else {
                    database
                };
                return Ok(RetirementProof::Owned(proof));
            }
            Ok(Some(_)) => return Ok(RetirementProof::Unproved),
            Ok(None) => {}
            Err(error) if empty_database || crate::index::is_corrupt_index_error(&error) => {}
            Err(error) if error.is::<crate::index::IncompatibleIndex>() && header.is_some() => {
                if !crate::index::is_older_plain_version(&database)? {
                    return Ok(RetirementProof::Unproved);
                }
            }
            Err(error)
                if error.chain().all(|cause| {
                    !cause.is::<std::io::Error>() && !cause.is::<rusqlite::Error>()
                }) =>
            {
                return Ok(RetirementProof::Unproved);
            }
            Err(error) => return Err(error),
        }
        Ok(if header.is_some() {
            RetirementProof::Owned(store.directory().join(OWNER_FILE))
        } else {
            RetirementProof::NoOwner
        })
    }
}

fn settings_or_empty(
    store: &FileStore,
    root: &str,
    files: &[PathBuf],
    directories: &[PathBuf],
) -> bool {
    // Taking the writer lock may recreate this file after an interruption
    // between deleting the proof and deleting the slot.
    if files
        .iter()
        .all(|file| file == &store.directory().join("writer.lock"))
    {
        return true;
    }
    // A provisional selection may have been listed before its first
    // publication. Its exact receipt can finish only verified settings.
    directories.len() == 1
        && files.iter().all(|file| {
            file.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == "writer.lock" || SETTINGS.contains(&name))
        })
        && settings_capture::capture_files(store, root).is_ok()
}

fn retirement_inventory_error(error: anyhow::Error) -> anyhow::Error {
    if error.chain().any(|cause| cause.is::<std::io::Error>()) {
        error
    } else {
        error.context(UnmanagedInventory)
    }
}

#[derive(Debug)]
struct UnmanagedInventory;
impl std::fmt::Display for UnmanagedInventory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("retirement inventory contains unmanaged state")
    }
}
impl std::error::Error for UnmanagedInventory {}

fn log_preserved_copy(error: anyhow::Error, path: &Path) {
    let detail = error.context(format!("retained earlier index copy {}", path.display()));
    crate::diagnostics::record_private_index_error(&detail.context(PreservedRetirementCopy));
}

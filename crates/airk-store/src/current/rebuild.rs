// SPDX-License-Identifier: Apache-2.0
//! Explicit, resumable disposal of obsolete derived state, including retained
//! source and extraction copies. Source files, model assets and saved settings stay.
use super::{CurrentScope, database, gate};
use crate::{FileStore, WriterLock, quota::Quota};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

/// Bound of the stored scope read from a previous-version index: a root of
/// 32,768 bytes, escaped in JSON, with the collection and incarnation.
const MAX_STORED_SCOPE_BYTES: usize = 256 * 1024;

pub(super) const MARKER: &str = "fts5-rebuild.json";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rebuild {
    version: u32,
    scope: CurrentScope,
}

fn read_marker(path: &Path) -> Result<Rebuild> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() <= 65_536,
        "invalid FTS5 rebuild intent"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(65_537).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65_536, "oversized FTS5 rebuild intent");
    let marker: Rebuild = serde_json::from_slice(&bytes)?;
    marker.scope.validate()?;
    ensure!(
        marker.version == 1 && serde_json::to_vec(&marker)? == bytes,
        "invalid FTS5 rebuild intent encoding/version"
    );
    Ok(marker)
}
fn derived(name: &str) -> bool {
    matches!(
        name,
        "current.sqlite3"
            | "current.sqlite3-journal"
            | "current.sqlite3-wal"
            | "current.sqlite3-shm"
            | "current-owner.json"
            | "current-bootstrap.json"
            | "current-runtime-bootstrap.json"
            | "objects"
            | "current-metadata"
            | "current-resources"
    ) || name
        .strip_prefix("lexical-")
        .is_some_and(|n| n.parse::<u64>().is_ok_and(|value| value.to_string() == n))
        || name.starts_with(".current-lexical-")
}
/// The plain index database and SQLite's files beside it.
fn plain_index_file(name: &str) -> bool {
    name.strip_prefix(crate::index::DATABASE_FILE)
        .is_some_and(|suffix| matches!(suffix, "" | "-wal" | "-shm" | "-journal"))
}
fn validate_tree(path: &Path, root: &Path, count: &mut usize, depth: usize) -> Result<()> {
    ensure!(depth <= 64, "FTS5 rebuild directory depth exceeded");
    *count += 1;
    ensure!(*count <= 1_000_000, "FTS5 rebuild inventory bound exceeded");
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        !metadata.file_type().is_symlink() && path.canonicalize()?.starts_with(root),
        "linked or escaped FTS5 rebuild target"
    );
    ensure!(
        metadata.is_dir() || metadata.is_file(),
        "unsupported FTS5 rebuild entry"
    );
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            validate_tree(&entry?.path(), root, count, depth + 1)?;
        }
    }
    Ok(())
}
impl FileStore {
    /// An old-format collection (the old current store, no plain index) is not
    /// read or converted: its derived state, owner header included, is removed
    /// so the next index creates a new plain index. Sources and settings stay.
    pub fn discard_old_format_index(
        &self,
        writer: &WriterLock,
        root: &str,
        collection: &str,
    ) -> Result<bool> {
        let directory = gate::check_writer(self, writer)?;
        if !self.plain_old_format()? {
            return Ok(false);
        }
        ensure!(
            directory.file_name().and_then(|v| v.to_str()) == Some(collection),
            "foreign old-format index disposal"
        );
        if let Ok(scope) = database::owned_scope(&directory) {
            ensure!(
                scope.root == root && scope.collection == collection,
                "foreign old-format index disposal"
            );
        }
        let _gate = gate::Gate::exclusive(self, writer)?;
        super::release_lexical_cache();
        writer.invalidate_census_before_mutation()?;
        let mut count = 0;
        let mut targets = Vec::new();
        let preserve_objects =
            crate::reset::retired_vector_assets(&directory)?.contains(&"objects/models");
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().context("non-UTF-8 collection entry")?;
            if (derived(name) || name == MARKER) && !(preserve_objects && name == "objects") {
                validate_tree(&entry.path(), &directory, &mut count, 0)?;
                targets.push(entry.path());
            }
        }
        for path in targets {
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
        }
        crate::store_fs::sync_parent(&directory)?;
        Ok(true)
    }

    /// Remove a plain index of the previous schema version (Decision 186) and
    /// SQLite's files beside it, so the rebuild creates a new one. Only an
    /// AIRX index of that version with this build's format marker, in a
    /// directory this collection owns, whose own stored scope is the owner's
    /// scope, incarnation included, is removed. Anything else stays: an index
    /// of another version or program is left for the rebuild to refuse as
    /// before, and one whose stored scope is missing, unreadable or another's
    /// fails the rebuild.
    fn discard_previous_plain_index(
        &self,
        writer: &WriterLock,
        root: &str,
        collection: &str,
    ) -> Result<bool> {
        let directory = gate::check_writer(self, writer)?;
        if !self.plain_previous_version()? {
            return Ok(false);
        }
        let scope = database::owned_scope(&directory)?;
        ensure!(
            scope.root == root
                && scope.collection == collection
                && directory.file_name().and_then(|v| v.to_str()) == Some(collection),
            "foreign previous-version index disposal"
        );
        let stored = crate::index::previous_version_meta(
            &directory.join(crate::index::DATABASE_FILE),
            super::plain::SCOPE_KEY,
            MAX_STORED_SCOPE_BYTES,
        )
        .and_then(|bytes| super::plain::decode_stored_scope(&bytes))
        .context("previous-version index without a readable scope is kept")?;
        ensure!(
            stored == scope,
            "previous-version index of another collection or incarnation is kept"
        );
        let _gate = gate::Gate::exclusive(self, writer)?;
        super::release_lexical_cache();
        writer.invalidate_census_before_mutation()?;
        // SQLite's files beside the database go first, so that an interrupted
        // removal never leaves a log beside a database created later.
        let mut targets = Vec::new();
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().context("non-UTF-8 collection entry")?;
            if plain_index_file(name) {
                ensure!(
                    fs::symlink_metadata(entry.path())?.is_file(),
                    "previous-version index is not a file"
                );
                targets.push((name == crate::index::DATABASE_FILE, entry.path()));
            }
        }
        targets.sort();
        for (_, path) in targets {
            fs::remove_file(path)?;
        }
        Ok(true)
    }

    /// Classify legacy removal while the current writer owns the collection.
    /// An interrupted rebuild remains destructive even after its old database
    /// and owner header have been removed.
    pub fn obsolete_rebuild_pending(&self, writer: &WriterLock) -> Result<bool> {
        let directory = gate::check_writer(self, writer)?;
        Ok(self.plain_old_format()?
            || self.plain_previous_version()?
            || directory.join(MARKER).try_exists()?
            || database::obsolete_lexical_scope(&directory)?.is_some())
    }

    /// Called only for an explicitly requested full rebuild. The durable marker
    /// survives interrupted deletion, so no half-cleared collection appears empty.
    pub fn rebuild_obsolete_index(
        &self,
        writer: &WriterLock,
        quota: &Quota,
        root: &str,
        collection: &str,
    ) -> Result<bool> {
        let directory = gate::check_writer(self, writer)?;
        // Compatible full reindex requests do not contend with readers here.
        if !self.obsolete_rebuild_pending(writer)? {
            return Ok(false);
        }
        if self.discard_old_format_index(writer, root, collection)? {
            return Ok(true);
        }
        if self.discard_previous_plain_index(writer, root, collection)? {
            return Ok(true);
        }
        let marker_path = directory.join(MARKER);
        let _gate = gate::Gate::exclusive(self, writer)?;
        super::release_lexical_cache();
        let marker = if marker_path.try_exists()? {
            let marker = read_marker(&marker_path)?;
            if directory.join(database::OWNER_FILE).try_exists()? {
                ensure!(
                    database::obsolete_lexical_scope(&directory)?.as_ref() == Some(&marker.scope),
                    "rebuild marker differs from collection owner"
                );
            }
            marker
        } else {
            let Some(scope) = database::obsolete_lexical_scope(&directory)? else {
                return Ok(false);
            };
            Rebuild { version: 1, scope }
        };
        ensure!(
            marker.scope.root == root
                && marker.scope.collection == collection
                && directory.file_name().and_then(|v| v.to_str()) == Some(collection),
            "foreign FTS5 rebuild request"
        );
        let mut targets = Vec::new();
        let mut count = 0;
        let preserve_objects =
            crate::reset::retired_vector_assets(&directory)?.contains(&"objects/models");
        for (root_entries, entry) in fs::read_dir(&directory)?.enumerate() {
            ensure!(
                root_entries < 16_384,
                "FTS5 rebuild root entry bound exceeded"
            );
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().context("non-UTF-8 collection entry")?;
            if derived(name) && !(preserve_objects && name == "objects") {
                validate_tree(&entry.path(), &directory, &mut count, 0)?;
                targets.push(entry.path());
            }
        }
        let grants = quota.current_grants(writer)?;
        ensure!(
            grants
                .iter()
                .all(|g| g.scope().incarnation == marker.scope.incarnation),
            "foreign recovery allowance prevents FTS5 rebuild"
        );
        if !marker_path.try_exists()? {
            let mut temporary = tempfile::NamedTempFile::new_in(&directory)?;
            temporary.write_all(&serde_json::to_vec(&marker)?)?;
            crate::durability::persist_synced(temporary, &marker_path)?;
        }
        for path in targets {
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
        }
        crate::store_fs::sync_parent(&directory)?;
        for grant in grants {
            grant.release(writer)?;
        }
        fs::remove_file(marker_path)?;
        crate::store_fs::sync_parent(&directory)?;
        Ok(true)
    }
}

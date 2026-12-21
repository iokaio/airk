// SPDX-License-Identifier: Apache-2.0
//! Qualified single-current-index storage foundation. Runtime adoption is separate.
pub mod analysis;
pub mod audit_witness;
pub(crate) mod clock;
pub mod collection;
mod database;
pub(crate) use database::discover_scope as discover_owned_scope_for_disposal;
pub mod discovery;
pub mod file_checks;
pub(crate) mod gate;
pub mod graph;
mod journal;
pub mod legacy_retirement;
pub mod lexical;
pub(crate) mod lexical_repair;
pub mod maintenance;
pub mod map;
pub mod metadata;
pub mod native_projection;
pub mod native_range;
pub mod plain;
#[cfg(test)]
pub(crate) mod plain_tests;
pub mod plain_writer;
pub mod policy_capsule;
pub mod postings;
#[cfg(test)]
mod publication_spike_tests;
pub mod query_projection;
mod read;
mod read_scope;
mod rebuild;
pub mod recent;
mod recent_events;
pub mod relationships;
pub mod resources;
#[cfg(test)]
mod scoped_import_tests;
pub mod source_examination;
pub mod source_policy;
pub mod text_range;
pub mod vector_map;
mod wal;
mod wal_budget;
#[cfg(test)]
mod wal_budget_spike;

pub use database::{DATABASE_VERSION, PAGE_BYTES, journal_bound};
pub use gate::CurrentGateContention;
pub use journal::{
    ArtifactChange, ArtifactVectorChanges, CapturedInput, CapturedInputs, CurrentCapacityChange,
    CurrentCommit, CurrentWriter, PendingTransaction, TransactionPhase,
};
mod admission;
pub use admission::{CurrentOpenContention, with_work_admission};
pub use read::{
    CurrentRead, CurrentReadContention, CurrentRequestExpired, PrivateIntegrityFailure,
};
/// Protect retained assets used by a helper without opening its project database.
pub struct CurrentObjectLease {
    _gate: gate::Gate,
}
impl crate::FileStore {
    pub fn pin_service_objects(&self) -> anyhow::Result<CurrentObjectLease> {
        anyhow::ensure!(
            self.collection_namespace()? == "collections-1.4",
            "service object lease requires service storage"
        );
        Ok(CurrentObjectLease {
            _gate: gate::Gate::shared(self)?,
        })
    }
}

/// Idle verification observers must not pin Windows files during derived-state
/// disposal or data-root relocation. No active request gates are released here.
pub(crate) fn release_lexical_cache() {
    lexical::cache::clear();
}

/// Drop this process's verification seals and their change-notification
/// handles for every store under `collection_directory`. One service process
/// shares these caches between hosted owners; an exiting owner calls this so
/// they do not outlive it. A live owner of the same collection only loses
/// reuse and re-verifies on its next read.
pub fn release_collection_caches(collection_directory: &std::path::Path) {
    if collection_directory.as_os_str().is_empty() {
        return; // An empty prefix would match every relative key.
    }
    // Lexical keys keep the caller's spelling; generation keys are canonical.
    let mut prefixes = vec![collection_directory.to_path_buf()];
    prefixes.extend(std::path::absolute(collection_directory).ok());
    prefixes.extend(collection_directory.canonicalize().ok());
    lexical::cache::release_under(&prefixes);
    crate::verified_cache::release_under(&prefixes);
}

use airk_core::{
    graph_storage::GraphHead,
    identity::{Incarnation, Sha256Digest, framed_digest},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const MAX_HEAD_BYTES: usize = 65_536;
// A scan admits 100,000 files by default. Files, vector occurrences and keyed
// map updates have different fan-out and must not share one small row ceiling.
pub const MAX_PENDING_INPUTS: usize = 100_000;
pub const MAX_PENDING_VECTOR_INPUTS: usize = 1_000_000;
pub const MAX_PENDING_MAP_CHANGES: usize = 4_000_000;
pub const MAX_PENDING_MAP_BYTES: usize = 1024 * 1024 * 1024;
/// Cumulative streamed metadata, not simultaneously resident payloads.
pub const MAX_CURRENT_METADATA_READ_BYTES: usize = 8 * 1024 * 1024 * 1024;
pub const MAX_INPUT_METADATA_BYTES: usize = 262_144;
pub const MAX_PENDING_METADATA_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_LEXICAL_MANIFEST_BYTES: usize = 1024 * 1024;

pub(crate) fn verify_lexical_manifest(bytes: &[u8], expected: Sha256Digest) -> Result<()> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX_LEXICAL_MANIFEST_BYTES,
        "current lexical manifest byte bound exceeded"
    );
    serde_json::from_slice::<serde_json::Value>(bytes)?;
    ensure!(
        framed_digest(b"current-lexical-manifest/1", &[bytes]) == expected,
        "current lexical manifest digest mismatch"
    );
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurrentScope {
    pub root: String,
    pub collection: String,
    pub incarnation: Incarnation,
}

impl CurrentScope {
    pub fn validate(&self) -> Result<()> {
        crate::validate_collection(&self.collection)?;
        ensure!(
            !self.root.is_empty() && self.root.len() <= 32_768 && !self.root.contains('\0'),
            "invalid current source root"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurrentHead {
    pub version: u32,
    pub scope: CurrentScope,
    pub sequence: u64,
    /// Authentication root for per-artifact and keyed current mappings.
    pub artifact_root: Sha256Digest,
    /// Sequence whose authenticated lexical state is selected by this head.
    /// Graph-only commits retain the prior lexical sequence.
    pub lexical_sequence: u64,
    pub lexical_commit: Sha256Digest,
    pub graph_head: GraphHead,
}

impl CurrentHead {
    /// A plain-index head is synthesized (index CONTRACT.md, "Head"): it has
    /// no graph allocation or Merkle root, and `live_nodes` counts the
    /// committed vector rows. Only the scope binding and sequences are checked.
    pub fn validate(&self) -> Result<()> {
        self.scope.validate()?;
        self.graph_head.scope.validate()?;
        ensure!(
            self.version == 2
                && self.sequence <= i64::MAX as u64
                && self.lexical_sequence <= self.sequence,
            "unsupported current head"
        );
        let graph = &self.graph_head.scope;
        ensure!(
            graph.collection == self.scope.collection
                && graph.root == self.scope.root
                && graph.incarnation == self.scope.incarnation,
            "current graph belongs to another collection"
        );
        Ok(())
    }
    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        ensure!(
            bytes.len() <= MAX_HEAD_BYTES,
            "current head exceeds byte bound"
        );
        Ok(bytes)
    }
    pub fn token(&self) -> Result<CurrentToken> {
        self.validate()?;
        Ok(CurrentToken {
            incarnation: self.scope.incarnation,
            sequence: self.sequence,
            digest: plain::head_digest(&self.scope, self.sequence),
        })
    }
}

/// Exact source reads remain single-current. Bounded older parent identities
/// are available only through authenticated recent-change metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurrentToken {
    pub incarnation: Incarnation,
    pub sequence: u64,
    pub digest: Sha256Digest,
}

impl crate::FileStore {
    /// Plain bootstrap is atomic. Retired recovery artifacts require reset
    /// and are classified by presence without opening or deleting them.
    pub fn require_current_runtime_format(&self) -> Result<()> {
        for name in [
            "current-runtime-bootstrap.json",
            "current.sqlite3-journal",
            "current.sqlite3-wal",
            "current.sqlite3-shm",
        ] {
            match std::fs::symlink_metadata(self.directory().join(name)) {
                Ok(_) => return Err(crate::index::IncompatibleIndex.into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    pub fn runtime_bootstrap(&self) -> Result<Option<Vec<u8>>> {
        use std::io::Read;
        let path = self.directory().join("current-runtime-bootstrap.json");
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        ensure!(
            metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() <= 2 << 20,
            "invalid runtime bootstrap ownership or size"
        );
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take((2 << 20) + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= 2 << 20,
            "runtime bootstrap exceeded byte bound"
        );
        Ok(Some(bytes))
    }
    pub fn write_runtime_bootstrap(&self, writer: &crate::WriterLock, bytes: &[u8]) -> Result<()> {
        use std::io::Write;
        gate::check_writer(self, writer)?;
        writer.invalidate_census_before_mutation()?;
        ensure!(
            bytes.len() <= 2 << 20 && self.runtime_bootstrap()?.is_none(),
            "invalid or existing runtime bootstrap"
        );
        let mut file = tempfile::NamedTempFile::new_in(self.directory())?;
        file.write_all(bytes)?;
        crate::durability::persist_synced(
            file,
            &self.directory().join("current-runtime-bootstrap.json"),
        )
    }
    pub fn finish_runtime_bootstrap(&self, writer: &crate::WriterLock) -> Result<()> {
        gate::check_writer(self, writer)?;
        writer.invalidate_census_before_mutation()?;
        std::fs::remove_file(self.directory().join("current-runtime-bootstrap.json"))?;
        crate::store_fs::sync_parent(self.directory())
    }
    pub(crate) fn current_owned_scope(&self) -> Result<Option<CurrentScope>> {
        if !self.directory().join(database::OWNER_FILE).try_exists()? {
            return Ok(None);
        }
        let _gate = gate::Gate::shared(self)?;
        let scope = database::owned_scope(self.directory())?;
        ensure!(
            self.collection_id()? == scope.collection,
            "foreign current owner"
        );
        Ok(Some(scope))
    }
    /// Read the bounded native owner through its retained directory while the
    /// caller's exact gate already excludes requests. Never reacquire that gate.
    pub(crate) fn current_owned_scope_under_gate(
        &self,
        gate: &gate::Gate,
    ) -> Result<Option<CurrentScope>> {
        use crate::store_fs::SetupDirectory;
        gate.require_store(self)?;
        let pin = SetupDirectory::open_canonical(self.directory())?;
        let identity = pin.identity()?;
        let scope = database::owned_scope_at(self.directory(), &pin)?;
        if let Some(scope) = &scope {
            ensure!(
                self.collection_id()? == scope.collection,
                "foreign current owner"
            );
        }
        gate.require_store(self)?;
        ensure!(
            SetupDirectory::open_canonical(self.directory())?.identity()? == identity,
            "current owner directory changed"
        );
        Ok(scope)
    }
    /// Run a writer operation with all committed-snapshot readers excluded.
    pub fn with_current_reader_exclusion<T>(
        &self,
        writer: &crate::WriterLock,
        operation: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let _gate = gate::Gate::exclusive(self, writer)?;
        operation()
    }

    pub(crate) fn current_deletion_gate(&self, writer: &crate::WriterLock) -> Result<gate::Gate> {
        gate::Gate::exclusive(self, writer)
    }

    /// Discover the persisted incarnation without consulting any old catalog.
    /// A missing owner is empty only if no current database/bootstrap exists;
    /// malformed or interrupted ownership is never silently reset.
    pub fn current_scope(&self, root: &str, collection: &str) -> Result<Option<CurrentScope>> {
        ensure!(
            !self.directory().join(rebuild::MARKER).try_exists()?,
            "FTS5 rebuild was interrupted; rebuild this index in AIRK Management to resume"
        );
        crate::validate_collection(collection)?;
        ensure!(
            self.collection_id()? == collection,
            "foreign current collection path"
        );
        if !self.directory().try_exists()? {
            return Ok(None);
        }
        let _gate = gate::Gate::shared(self)?;
        // The scope lives in the plain index. A directory with only an old
        // index has none: it is never read and the writer rebuilds it.
        plain::scope_at(self.directory(), root, collection)
    }

    /// Read the captured capacity bound before opening a recovering writer.
    pub fn current_database_capacity(&self, scope: &CurrentScope) -> Result<u64> {
        scope.validate()?;
        ensure!(
            self.collection_id()? == scope.collection,
            "foreign current capacity collection"
        );
        database::check_owner(self.directory(), scope)
    }
}

pub(crate) fn decode_head(bytes: &[u8], scope: &CurrentScope) -> Result<CurrentHead> {
    ensure!(
        bytes.len() <= MAX_HEAD_BYTES,
        "current head exceeds byte bound"
    );
    let head: CurrentHead = serde_json::from_slice(bytes)?;
    ensure!(
        head.canonical_bytes()? == bytes && &head.scope == scope,
        "foreign or noncanonical current head"
    );
    Ok(head)
}

/// Relocation already holds the exclusive root lifecycle lock. Read the
/// committed plain snapshot without acquiring another lifecycle lease.
pub(crate) fn frozen_roots(
    directory: &std::path::Path,
) -> Result<std::collections::BTreeMap<String, String>> {
    use anyhow::Context;
    let store = crate::FileStore::new(directory);
    ensure!(
        !directory.join("current.sqlite3").try_exists()?,
        crate::index::IncompatibleIndex
    );
    let scope = database::owned_scope(directory)?;
    let path = directory.join(crate::index::DATABASE_FILE);
    ensure!(path.try_exists()?, "current relocation index missing");
    crate::managed_collection::reject_file_aliases(&path, &std::fs::symlink_metadata(&path)?)?;
    let read = store.plain_read()?;
    ensure!(
        store.collection_id()? == scope.collection
            && read.scope() == &scope
            && read.reader().meta(plain::SCOPE_KEY)? == Some(serde_json::to_vec(&scope)?),
        "foreign or noncanonical current head"
    );
    let state = read
        .collection_state()?
        .context("current relocation configuration missing")?;
    let mut roots = crate::roots::RootConfig::load(directory, &scope.root)?.roots;
    roots.insert(String::new(), scope.root);
    for (alias, path) in state.configuration.roots {
        roots.insert(format!("published:{alias}"), path);
    }
    Ok(roots)
}

#[cfg(test)]
mod tests;

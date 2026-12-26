// SPDX-License-Identifier: Apache-2.0
//! `CurrentRead` over the plain index store: opening a snapshot, synthesizing
//! the head, and reading retained extraction, source and resources from it.
//! The mapping is fixed by `crate::index` CONTRACT.md, "Mapping of the current
//! index".
use super::{CurrentHead, CurrentRead, CurrentScope, collection::CollectionState, gate::Gate};
use crate::index::{DATABASE_FILE, FORMAT, IncompatibleIndex, IndexReader, IndexWriter};
use airk_core::{
    Artifact,
    graph_storage::{GraphHead, GraphScope},
    identity::{Sha256Digest, framed_digest},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;

/// The old store's database, which the plain index never reads.
const OLD_DATABASE: &str = "current.sqlite3";
const MAX_RETAINED_BYTES: u64 = airk_core::extraction::MAX_PAYLOAD_BYTES as u64;
/// Caller meta keys of the plain index (mapping contract).
pub const SCOPE_KEY: &str = "scope";
pub const COLLECTION_STATE_KEY: &str = "collection_state";
/// The last completed full reconciliation (`index_freshness::Reconciliation`).
/// It names the publication it covers, so a later one cannot borrow it.
pub const RECONCILIATION_KEY: &str = "reconciliation";
pub const LEXICAL_COMMIT_KEY: &str = "lexical_commit";

/// A completed scan of a whole folder, as the index recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinishedScan {
    pub check: airk_core::index_freshness::Reconciliation,
    /// The digest of the exclusions that the scan used. Absent if it used none,
    /// and if the index no longer tells which ones it used.
    pub source_policy: Option<Sha256Digest>,
}

/// The digest of a publication's artifact root (contract: `airk-index/root/1`).
pub fn artifact_root(scope: &CurrentScope, sequence: u64) -> Sha256Digest {
    framed_digest(
        b"airk-index/root/1",
        &[scope.incarnation.as_bytes(), &sequence.to_be_bytes()],
    )
}

/// The lexical commit of the publication that last changed lexical rows.
pub fn lexical_commit(scope: &CurrentScope, sequence: u64) -> Sha256Digest {
    framed_digest(
        b"airk-index/lexical/1",
        &[scope.incarnation.as_bytes(), &sequence.to_be_bytes()],
    )
}

/// The token digest of a synthesized head (contract: `current-index-head/3`).
pub fn head_digest(scope: &CurrentScope, sequence: u64) -> Sha256Digest {
    framed_digest(
        b"current-index-head/3",
        &[
            scope.incarnation.as_bytes(),
            &sequence.to_be_bytes(),
            FORMAT.as_bytes(),
        ],
    )
}

/// The stored reconciliation record. Its size is checked before it is loaded.
pub(super) fn stored_reconciliation(
    index: &IndexReader,
) -> Result<Option<airk_core::index_freshness::Reconciliation>> {
    use airk_core::index_freshness::{MAX_RECONCILIATION_BYTES, Reconciliation};
    index
        .bounded_meta(RECONCILIATION_KEY, MAX_RECONCILIATION_BYTES)?
        .as_deref()
        .map(Reconciliation::decode)
        .transpose()
}

/// `verify_plain_snapshot_with_stop` was interrupted by its SQLite progress
/// handler at a safe boundary; never misclassified as index damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifySnapshotInterrupted;
impl std::fmt::Display for VerifySnapshotInterrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("plain index verification interrupted at a safe boundary")
    }
}
impl std::error::Error for VerifySnapshotInterrupted {}

impl CurrentRead {
    /// Verify the exact pinned publication while the matching writer is held.
    pub fn verify_plain_snapshot(
        &self,
        store: &crate::FileStore,
        writer: &crate::WriterLock,
    ) -> Result<u64> {
        self.verify_plain_snapshot_with_stop(store, writer, || false)
    }

    /// Verify the exact pinned publication while polling `should_stop` via
    /// SQLite's progress handler so long integrity checks stop promptly.
    pub fn verify_plain_snapshot_with_stop<F>(
        &self,
        store: &crate::FileStore,
        writer: &crate::WriterLock,
        should_stop: F,
    ) -> Result<u64>
    where
        F: FnMut() -> bool + Send + 'static,
    {
        let directory = super::gate::check_writer(store, writer)?;
        ensure!(
            directory == self.native_directory().canonicalize()?,
            "plain Verify reader and writer select different stores"
        );
        self.live()?;
        let tail =
            IndexWriter::verify_snapshot_with_stop(&directory, self.head().sequence, should_stop)
                .map_err(|error| {
                if error
                    .downcast_ref::<rusqlite::Error>()
                    .is_some_and(|sqlite| {
                        sqlite.sqlite_error_code()
                            == Some(rusqlite::ErrorCode::OperationInterrupted)
                    })
                {
                    return anyhow::Error::new(VerifySnapshotInterrupted);
                }
                if error
                    .downcast_ref::<rusqlite::Error>()
                    .is_some_and(|sqlite| {
                        matches!(
                            sqlite.sqlite_error_code(),
                            Some(
                                rusqlite::ErrorCode::DatabaseCorrupt
                                    | rusqlite::ErrorCode::NotADatabase
                            )
                        )
                    })
                {
                    error.context(super::PrivateIntegrityFailure)
                } else {
                    error
                }
            })?;
        self.live()?;
        Ok(tail)
    }
}

fn old_index_present(directory: &Path) -> Result<bool> {
    Ok(directory.join(OLD_DATABASE).try_exists()?
        || directory.join(super::database::OWNER_FILE).try_exists()?)
}

/// The scope stored in a directory's plain index, when it has one. A
/// directory holding only an old index has none: it is not read, and the
/// writer rebuilds it.
pub(super) fn scope_at(
    directory: &Path,
    root: &str,
    collection: &str,
) -> Result<Option<CurrentScope>> {
    if !directory.join(DATABASE_FILE).try_exists()? {
        return Ok(None);
    }
    let index = IndexReader::open(directory)?;
    let scope = stored_scope(&index)?;
    ensure!(
        scope.root == root && scope.collection == collection,
        "foreign current index scope"
    );
    Ok(Some(scope))
}

fn stored_scope(index: &IndexReader) -> Result<CurrentScope> {
    let bytes = index.meta(SCOPE_KEY)?.ok_or_else(|| {
        anyhow::Error::new(crate::index::CorruptIndex(
            "index scope missing; rebuild the index".into(),
        ))
    })?;
    decode_stored_scope(&bytes)
}

pub(super) fn decode_stored_scope(bytes: &[u8]) -> Result<CurrentScope> {
    if let Err(error) = serde_json::from_slice::<serde_json::Value>(bytes)
        && (error.is_syntax() || error.is_eof())
    {
        return Err(crate::index::CorruptIndex::proved_by(
            "index scope JSON is corrupt",
            error,
        ));
    }
    let scope: CurrentScope = serde_json::from_slice(bytes)?;
    scope.validate()?;
    if serde_json::to_vec(&scope)? != bytes {
        return Err(anyhow::Error::new(crate::index::CorruptIndex(
            "noncanonical index scope; rebuild the index".into(),
        )));
    }
    Ok(scope)
}

pub(super) fn publication_state(index: &IndexReader) -> Result<Option<CollectionState>> {
    index
        .meta(COLLECTION_STATE_KEY)?
        .as_deref()
        .map(CollectionState::decode_plain)
        .transpose()
        .map_err(|error| {
            let damaged = error
                .downcast_ref::<serde_json::Error>()
                .is_some_and(|json| json.is_syntax() || json.is_eof());
            if damaged {
                crate::index::CorruptIndex::proved_by("index collection state is corrupt", error)
            } else {
                error
            }
        })
}
/// The head a reader reports for this snapshot, and its collection state.
pub(super) fn synthesize_head(
    index: &IndexReader,
    scope: &CurrentScope,
) -> Result<(CurrentHead, Option<CollectionState>)> {
    ensure!(
        stored_scope(index)? == *scope,
        "foreign current index scope"
    );
    let sequence = index.sequence();
    let lexical = match index.meta(LEXICAL_COMMIT_KEY)? {
        Some(bytes) => Sha256Digest::from_bytes(bytes.try_into().map_err(|_| {
            anyhow::Error::new(crate::index::CorruptIndex(
                "index lexical commit has the wrong length".into(),
            ))
        })?),
        // A new index before its first lexical publication.
        None => lexical_commit(scope, 0),
    };
    let state = publication_state(index)?;
    let graph_head = GraphHead::empty(GraphScope {
        root: scope.root.clone(),
        collection: scope.collection.clone(),
        incarnation: scope.incarnation,
        graph_instance: scope.incarnation,
        specification: framed_digest(b"current-lexical-only/1", &[]),
        record_bytes: 200,
    })?;
    let head = CurrentHead {
        version: 2,
        scope: scope.clone(),
        sequence,
        artifact_root: artifact_root(scope, sequence),
        lexical_sequence: sequence,
        lexical_commit: lexical,
        graph_head,
    };
    head.validate()?;
    Ok((head, state))
}

pub(super) fn open_reader(
    store: &crate::FileStore,
    scope: &CurrentScope,
    gate: Gate,
    deadline: Option<std::time::Instant>,
    clock: Arc<dyn super::clock::RequestClock>,
    writer_active: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> Result<CurrentRead> {
    let directory = store.directory();
    if !directory.join(DATABASE_FILE).try_exists()? {
        if old_index_present(directory)? {
            return Err(anyhow::Error::new(IncompatibleIndex)
                .context("this collection holds an old-format index; rebuild the index"));
        }
        anyhow::bail!("current index missing; run airk index refresh");
    }
    let index = super::database::with_wal_recovery(|| IndexReader::open_nowait(directory))?;
    let (head, state) = synthesize_head(&index, scope)?;
    Ok(CurrentRead {
        frozen_sources: Default::default(),
        source_policy_fence: Default::default(),
        source_policy: Default::default(),
        read_scope: Default::default(),
        read_scope_fence: Default::default(),
        read_scope_restricts_paths: Default::default(),
        scope_endpoints: Default::default(),
        scope_origin_budget: Default::default(),
        index: std::sync::Mutex::new(index),
        head,
        state,
        private_query: Default::default(),
        directory: directory.to_path_buf(),
        deadline,
        clock,
        writer_active,
        _gate: gate,
    })
}

pub(super) fn decode_retained_payload(
    compact: &Artifact,
    profile: &airk_core::extraction::ExtractionProfile,
    bytes: &[u8],
) -> Result<(Artifact, airk_core::extraction::ExtractionPayload)> {
    let reference = compact
        .retained
        .as_ref()
        .context("retained reference missing")?;
    let payload: airk_core::extraction::ExtractionPayload = serde_json::from_slice(bytes)?;
    let artifact = airk_core::binding::bind_payload(
        &payload,
        profile,
        airk_core::binding::ArtifactBinding {
            path: &compact.path,
            source_hash: compact.content_hash.parse()?,
            source_bytes: compact.bytes,
        },
    )?;
    ensure!(
        artifact.retained.is_none()
            && artifact.path == compact.path
            && artifact.content_hash == compact.content_hash
            && artifact.bytes == compact.bytes
            && artifact.language == compact.language
            && artifact.extraction_method == compact.extraction_method
            && artifact.parse_status == compact.parse_status
            && artifact.chunks.len() == reference.chunks
            && artifact.extracted_bytes() == reference.extracted_bytes
            && artifact.facts.len() == reference.facts,
        "retained artifact does not match pinned inventory"
    );
    Ok((artifact, payload))
}

fn checked_retained_source(compact: &Artifact, text: String) -> Result<Vec<u8>> {
    let bytes = text.into_bytes();
    ensure!(
        bytes.len() == compact.bytes
            && format!("{:x}", Sha256::digest(&bytes)) == compact.content_hash,
        "stored source of {:?} does not match its content hash; rebuild the index",
        compact.path
    );
    Ok(bytes)
}

impl CurrentRead {
    /// The stored payload bytes of a compact record, bound to this snapshot's row.
    fn stored_payload(&self, compact: &Artifact, maximum: u64) -> Result<Vec<u8>> {
        self.require_path(&compact.path)?;
        let reference = compact
            .retained
            .as_ref()
            .context("retained reference missing")?;
        ensure!(
            reference.legacy_origin.is_none(),
            "legacy saved evidence is not available in this index; rebuild the index"
        );
        ensure!(
            reference.object_bytes as u64 <= maximum.min(MAX_RETAINED_BYTES),
            "artifact exceeds request byte limit"
        );
        let row = self
            .file_row(&compact.path)?
            .with_context(|| format!("indexed path {:?} is not in this snapshot", compact.path))?;
        let digest: Sha256Digest = reference.object.parse()?;
        ensure!(
            row.payload == digest && row.source_hash.to_string() == compact.content_hash,
            "retained extraction differs from the indexed record of {:?}",
            compact.path
        );
        let bytes = self
            .with_index(|index| index.payload(&digest))
            .with_context(|| {
                format!(
                    "load retained extraction for indexed path {:?}",
                    compact.path
                )
            })?;
        ensure!(
            bytes.len() == reference.object_bytes,
            "retained artifact length does not match pinned inventory"
        );
        Ok(bytes)
    }

    fn decode_retained(
        &self,
        compact: &Artifact,
        maximum: u64,
    ) -> Result<(Artifact, airk_core::extraction::ExtractionPayload)> {
        let reference = compact
            .retained
            .as_ref()
            .context("retained reference missing")?;
        let profile = reference
            .profile
            .as_ref()
            .context("obsolete extraction format; rebuild the index")?;
        let bytes = self.stored_payload(compact, maximum)?;
        decode_retained_payload(compact, profile, &bytes)
    }

    /// The full artifact of a compact record, rebuilt from this snapshot's payload.
    pub fn load_retained(&self, compact: &Artifact) -> Result<Artifact> {
        self.load_retained_bounded(compact, MAX_RETAINED_BYTES)
    }

    pub fn load_retained_bounded(&self, compact: &Artifact, maximum: u64) -> Result<Artifact> {
        Ok(self.decode_retained(compact, maximum)?.0)
    }

    /// Load the artifact and any original text from the same pinned payload.
    pub fn load_retained_and_source(
        &self,
        compact: &Artifact,
    ) -> Result<(Artifact, Option<Vec<u8>>)> {
        let (artifact, payload) = self.decode_retained(compact, MAX_RETAINED_BYTES)?;
        let source = if self.retained_source_available(compact) {
            // Preserve the scope and liveness check at the source-read boundary.
            self.require_path(&compact.path)?;
            self.live()?;
            Some(checked_retained_source(compact, payload.text)?)
        } else {
            self.verify_retained_source(compact)?;
            None
        };
        Ok((artifact, source))
    }

    /// One decode supplies both the evidence projection and the extraction
    /// coordinates needed by semantic-unit planning.
    pub fn load_retrieval_artifact(
        &self,
        compact: &Artifact,
    ) -> Result<airk_core::RetrievalArtifact> {
        let reference = compact
            .retained
            .as_ref()
            .context("semantic extraction metadata missing; rebuild the index")?;
        let profile = reference
            .profile
            .as_ref()
            .context("obsolete extraction format; rebuild the index")?;
        ensure!(
            profile.chunk_version == 3,
            "obsolete semantic extraction format; rebuild the index"
        );
        let (artifact, payload) = self.decode_retained(compact, MAX_RETAINED_BYTES)?;
        Ok(airk_core::RetrievalArtifact {
            artifact,
            profile: profile.clone(),
            payload,
            payload_digest: reference.object.parse()?,
        })
    }

    pub fn load_extraction_payload(
        &self,
        compact: &Artifact,
    ) -> Result<airk_core::extraction::ExtractionPayload> {
        Ok(self.decode_retained(compact, MAX_RETAINED_BYTES)?.1)
    }

    /// Whether this index holds the source bytes of a file (decision Q5:
    /// only `utf8` extractions, whose payload text is the source).
    pub fn retained_source_available(&self, compact: &Artifact) -> bool {
        compact.extraction_method == "utf8"
            && compact
                .retained
                .as_ref()
                .is_some_and(|reference| reference.legacy_origin.is_none())
    }

    /// The original bytes of a `utf8` file. Other files have no stored source.
    pub fn read_retained_source(&self, compact: &Artifact) -> Result<Vec<u8>> {
        self.read_retained_source_bounded(compact, MAX_RETAINED_BYTES)
    }

    /// Authenticate the same source while admitting at most `maximum` payload bytes.
    pub fn read_retained_source_bounded(
        &self,
        compact: &Artifact,
        maximum: u64,
    ) -> Result<Vec<u8>> {
        ensure!(
            self.retained_source_available(compact),
            "the index does not keep the source of {:?} (extraction {:?}); read the file itself",
            compact.path,
            compact.extraction_method
        );
        let (_, payload) = self.decode_retained(compact, maximum)?;
        checked_retained_source(compact, payload.text)
    }

    /// The stored record names the same source as the file row (Q5). This
    /// does not read source bytes; no copy is kept for most files.
    pub fn verify_retained_source(&self, compact: &Artifact) -> Result<()> {
        self.require_path(&compact.path)?;
        let row = self
            .file_row(&compact.path)?
            .with_context(|| format!("indexed path {:?} is not in this snapshot", compact.path))?;
        ensure!(
            row.source_hash.to_string() == compact.content_hash,
            "indexed record of {:?} differs from its stored source hash",
            compact.path
        );
        Ok(())
    }

    /// A stored resource body under its key.
    pub(crate) fn resource_body(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.with_index(|index| index.resource(key))
    }

    /// The last completed full reconciliation recorded with this snapshot.
    /// The caller compares its publication with the one being read.
    pub fn reconciliation(&self) -> Result<Option<airk_core::index_freshness::Reconciliation>> {
        self.with_index(stored_reconciliation)
    }

    /// Selected snapshot counts for status, without decoding any record.
    pub fn indexed_file_count(&self) -> Result<u64> {
        self.with_index(|index| index.file_count())
    }
}

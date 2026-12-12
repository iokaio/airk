// SPDX-License-Identifier: Apache-2.0
//! The single writer of one plain index: one SQLite transaction per batch.
use super::{
    DATABASE_FILE, FORMAT, FileChange, FileEntry, FileStat, MAX_METADATA_BYTES, MAX_RECORD_BYTES,
    MAX_RESOURCE_BYTES, ResourceChange, schema, validate_path, vector_retirement,
    vectors::{self, VectorFile},
};
use crate::current::semantic_work::{
    SEMANTIC_WORK_RESOURCE, SemanticWork, StaleVectorRegeneration,
};
use airk_core::identity::Sha256Digest;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::path::{Path, PathBuf};

/// Citation units of one file; the old store allowed the same number.
pub const MAX_CHUNKS_PER_FILE: usize = 8192;
pub const MAX_SELECTORS_PER_FILE: usize = 65_536;
pub const MAX_UNITS_PER_FILE: usize = airk_core::extraction::MAX_EXTRACTION_CHUNKS;

const STATE_NOT_SELECTED: i64 = 0;
const STATE_PENDING: i64 = 1;
const STATE_DONE: i64 = 2;
const STATE_FAILED: i64 = 3;

/// One base publication: changed files, stat refreshes and resources, in one
/// transaction.
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub files: Vec<FileChange>,
    /// Unchanged files whose observed stat moved; no new sequence on their own.
    pub stats: Vec<(String, FileStat)>,
    pub resources: Vec<ResourceChange>,
    /// Caller meta values (for example `scope` or `collection_state`), written
    /// in the same transaction. The engine's own keys are refused.
    pub meta: Vec<(String, Vec<u8>)>,
}

/// Meta keys the engine owns; a batch may not write them.
pub(super) const ENGINE_META_KEYS: [&str; 7] = [
    "format",
    "sequence",
    "vector_dimensions",
    "vector_pipeline",
    "vector_engine",
    "vector_generation",
    "vector_rows",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub sequence: u64,
    pub files_changed: usize,
    pub chunks_added: u64,
    pub payloads_written: usize,
}

/// The embedding pipeline that produced every row of the vector file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorSetup {
    pub dimensions: u32,
    pub pipeline: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitEntry {
    pub ordinal: u32,
    pub embedding_key: Sha256Digest,
    /// The caller's member spans, returned unchanged with a vector hit.
    pub members: Vec<u8>,
}

/// One file's semantic units, planned against the source hash it names.
#[derive(Clone, Debug)]
pub struct FileVectors {
    pub path: String,
    pub source_hash: Sha256Digest,
    pub units: Vec<UnitEntry>,
    /// Planning or inference failed for this file; it stays without units.
    pub failed: bool,
}

#[derive(Clone, Debug)]
pub struct VectorBatch {
    pub setup: VectorSetup,
    pub files: Vec<FileVectors>,
    /// Vectors for keys that may be new. Keys already stored are ignored.
    pub vectors: Vec<(Sha256Digest, Vec<f32>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorCommit {
    pub sequence: u64,
    pub rows_added: u64,
    pub files_done: usize,
    /// Files whose source changed or that were removed after planning.
    pub files_stale: usize,
}

pub(crate) struct RegenerationGuard<'a> {
    pub sequence: u64,
    pub generation: u64,
    pub work: &'a SemanticWork,
}

pub struct IndexWriter {
    directory: PathBuf,
    connection: Connection,
}

#[derive(Clone, Copy)]
pub(crate) struct FtsWitness<'a> {
    pub path: &'a str,
    pub terms: &'a [&'a str],
    pub expected: Option<(u32, Sha256Digest, &'a [u8])>,
}

#[derive(Clone)]
pub(crate) struct FtsRestore<'a> {
    pub sequence: u64,
    pub source_hash: Sha256Digest,
    pub payload_digest: Sha256Digest,
    pub canonical_terms: &'a str,
    pub missing: FtsWitness<'a>,
    pub positive: FtsWitness<'a>,
    pub no_match: FtsWitness<'a>,
}

pub(crate) const FTS_RESTORE_MAX_BYTES: usize = 32 * 1024;

pub(crate) struct FtsPublicationSnapshot {
    pub sequence: u64,
    pub scope: Vec<u8>,
    pub collection_state: Vec<u8>,
    pub lexical_commit: Sha256Digest,
}

pub(crate) enum FtsPublication<'a> {
    #[cfg(test)]
    Detached,
    Current {
        scope: &'a crate::current::CurrentScope,
        collection_state: &'a [u8],
        lexical_commit: Sha256Digest,
    },
}

fn verify_fts_witness(
    transaction: &Transaction<'_>,
    witness: FtsWitness<'_>,
    expected: Option<(u32, Sha256Digest, &[u8])>,
) -> Result<()> {
    validate_path(witness.path)?;
    ensure!(
        witness.terms.len() <= 8
            && witness
                .terms
                .iter()
                .all(|term| !term.is_empty() && term.len() <= 256),
        "FTS repair witness exceeds term bounds"
    );
    let query = super::LexicalQuery {
        terms: witness
            .terms
            .iter()
            .map(|term| (*term).to_owned())
            .collect(),
        path_prefix: None,
        paths: Some(vec![witness.path.to_owned()]),
        limit: 1,
        ranked: false,
    };
    let (hits, more) = super::IndexReader::lexical_on(transaction, &query)?;
    ensure!(!more, "FTS repair witness is ambiguous");
    match (hits.as_slice(), expected) {
        ([], None) => {}
        ([hit], Some((ordinal, stable_id, citation))) => ensure!(
            hit.path == witness.path
                && hit.ordinal == ordinal
                && hit.stable_id == stable_id
                && hit.citation.as_slice() == citation,
            "FTS repair witness evidence differs"
        ),
        _ => anyhow::bail!("FTS repair witness match differs"),
    }
    Ok(())
}

impl IndexWriter {
    pub(crate) fn fts_publication_snapshot(directory: &Path) -> Result<FtsPublicationSnapshot> {
        use crate::current::{MAX_INPUT_METADATA_BYTES, map::MAX_VALUE_BYTES, plain_writer};

        let mut connection = schema::open_reader_nowait(&directory.join(DATABASE_FILE))?;
        let transaction = connection.transaction()?;
        Ok(FtsPublicationSnapshot {
            sequence: sequence(&transaction)?,
            scope: schema::require_meta_blob(
                &transaction,
                plain_writer::SCOPE_KEY,
                MAX_INPUT_METADATA_BYTES,
            )?,
            collection_state: schema::require_meta_blob(
                &transaction,
                plain_writer::COLLECTION_STATE_KEY,
                MAX_VALUE_BYTES,
            )?,
            lexical_commit: digest_from(schema::require_meta_blob(
                &transaction,
                plain_writer::LEXICAL_COMMIT_KEY,
                32,
            )?)?,
        })
    }

    #[cfg(test)]
    pub(super) fn restore_missing_fts_row(
        &mut self,
        proposal: &FtsRestore<'_>,
        deadline: std::time::Instant,
        cancelled: impl Fn() -> bool,
    ) -> Result<u64> {
        Self::restore_fts(
            &self.directory,
            proposal,
            FtsPublication::Detached,
            deadline,
            cancelled,
            |_, _| unreachable!("detached repair uses the raw source"),
        )
    }

    /// Repair one derived row under the Current owner's checked writer permit.
    /// The detached unit fixture uses its entire raw source as the only chunk.
    pub(crate) fn restore_fts(
        directory: &Path,
        proposal: &FtsRestore<'_>,
        publication: FtsPublication<'_>,
        deadline: std::time::Instant,
        cancelled: impl Fn() -> bool,
        current_chunk_terms: impl FnOnce(&[u8], &[u8]) -> Result<String>,
    ) -> Result<u64> {
        use crate::current::{lexical, plain_writer};
        use sha2::{Digest, Sha256};
        use std::time::Instant;

        const MAX_BYTES: usize = FTS_RESTORE_MAX_BYTES;

        let check_budget = || {
            ensure!(!cancelled(), "FTS repair cancelled");
            ensure!(Instant::now() < deadline, "FTS repair deadline expired");
            Ok::<(), anyhow::Error>(())
        };
        check_budget()?;
        let (ordinal, stable_id, citation) = proposal
            .missing
            .expected
            .context("missing expected repair evidence")?;
        ensure!(
            proposal.positive.expected.is_some()
                && proposal.no_match.expected.is_none()
                && proposal.missing.path != proposal.positive.path
                && citation.len() <= MAX_BYTES
                && proposal.canonical_terms.len() <= MAX_BYTES,
            "invalid FTS repair proposal"
        );
        validate_path(proposal.missing.path)?;
        ensure!(
            lexical::stable_id(proposal.missing.path, u64::from(ordinal))? == stable_id,
            "FTS repair stable identity differs"
        );

        let mut connection = schema::open_writer_nowait(&directory.join(DATABASE_FILE))?;
        connection.progress_handler(1000, Some(move || Instant::now() >= deadline))?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        check_budget()?;
        ensure!(
            sequence(&transaction)? == proposal.sequence,
            "FTS repair publication is stale"
        );
        let current_scope = match &publication {
            #[cfg(test)]
            FtsPublication::Detached => {
                ensure!(
                    ordinal == 0 && proposal.payload_digest == proposal.source_hash,
                    "detached FTS repair requires one raw source chunk"
                );
                for key in [
                    plain_writer::SCOPE_KEY,
                    plain_writer::COLLECTION_STATE_KEY,
                    plain_writer::LEXICAL_COMMIT_KEY,
                ] {
                    ensure!(
                        schema::meta_blob(&transaction, key)?.is_none(),
                        "FTS repair proof requires a detached index"
                    );
                }
                None
            }
            FtsPublication::Current {
                scope,
                collection_state,
                lexical_commit,
            } => {
                ensure!(
                    schema::meta_blob_matches(
                        &transaction,
                        plain_writer::SCOPE_KEY,
                        &serde_json::to_vec(scope)?
                    )? && schema::meta_blob_matches(
                        &transaction,
                        plain_writer::COLLECTION_STATE_KEY,
                        collection_state
                    )? && schema::meta_blob_matches(
                        &transaction,
                        plain_writer::LEXICAL_COMMIT_KEY,
                        digest_bytes(lexical_commit)
                    )?,
                    "FTS repair Current publication metadata differs"
                );
                Some(*scope)
            }
        };
        let (id, raw_bytes, encoding, body, record, missing): (i64, i64, u8, Vec<u8>, Vec<u8>, bool) = transaction
            .query_row(
                "SELECT c.id, p.raw_bytes, p.encoding, p.body, f.record, \
                   NOT EXISTS(SELECT 1 FROM fts WHERE fts.rowid=c.id) \
                 FROM chunks c JOIN files f ON f.id=c.file_id JOIN payloads p ON p.digest=f.payload \
                 WHERE f.path=?1 AND f.source_hash=?2 AND f.payload=?3 AND c.ordinal=?4 \
                   AND c.stable_id=?5 AND c.citation=?6 AND p.raw_bytes BETWEEN 0 AND ?7 \
                   AND length(p.body)<=?7 AND length(f.record)<=?7 \
                   AND (?8 OR NOT EXISTS(SELECT 1 FROM chunks other \
                     WHERE other.file_id=f.id AND other.id<>c.id))",
                params![
                    proposal.missing.path,
                    digest_bytes(&proposal.source_hash),
                    digest_bytes(&proposal.payload_digest),
                    ordinal,
                    digest_bytes(&stable_id),
                    citation,
                    i64::try_from(MAX_BYTES)?,
                    current_scope.is_some(),
                ],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
            )
            .optional()?
            .context("FTS repair retained chunk binding differs or exceeds bounds")?;
        ensure!(missing, "FTS repair requires an absent row");
        let raw = super::decode_payload(encoding, u64::try_from(raw_bytes)?, &body)?;
        ensure!(
            Sha256Digest::from_bytes(Sha256::digest(&raw).into()) == proposal.payload_digest,
            "FTS repair retained payload digest differs"
        );
        let canonical_terms = match publication {
            FtsPublication::Current { .. } => current_chunk_terms(&record, &raw)?,
            #[cfg(test)]
            FtsPublication::Detached => {
                let source = std::str::from_utf8(&raw)?;
                ensure!(!source.is_empty(), "FTS repair retained source is empty");
                lexical::chunk_terms(proposal.missing.path, source)
            }
        };
        ensure!(
            !proposal.canonical_terms.is_empty() && canonical_terms == proposal.canonical_terms,
            "FTS repair canonical terms differ"
        );
        verify_fts_witness(&transaction, proposal.missing, None)?;
        verify_fts_witness(&transaction, proposal.positive, proposal.positive.expected)?;
        verify_fts_witness(&transaction, proposal.no_match, None)?;
        check_budget()?;
        transaction.execute(
            "INSERT INTO fts(rowid,terms) VALUES(?1,?2)",
            params![id, proposal.canonical_terms],
        )?;
        verify_fts_witness(&transaction, proposal.missing, proposal.missing.expected)?;
        verify_fts_witness(&transaction, proposal.positive, proposal.positive.expected)?;
        verify_fts_witness(&transaction, proposal.no_match, None)?;
        let next = proposal
            .sequence
            .checked_add(1)
            .context("index sequence overflow")?;
        if let Some(scope) = current_scope {
            let lexical_commit = plain_writer::lexical_commit(scope, next);
            schema::set_meta(
                &transaction,
                plain_writer::LEXICAL_COMMIT_KEY,
                digest_bytes(&lexical_commit),
            )?;
        }
        schema::set_meta(&transaction, "sequence", i64::try_from(next)?)?;
        check_budget()?;
        transaction.commit()?;
        Ok(next)
    }
}

fn vector_file_id(
    transaction: &Transaction<'_>,
    file: &FileVectors,
    regeneration: bool,
) -> Result<Option<i64>> {
    let stored: Option<(i64, Vec<u8>, i64)> = transaction
        .query_row(
            "SELECT id,source_hash,vector_state FROM files WHERE path=?1",
            [&file.path],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(stored
        .filter(|(_, hash, state)| {
            hash == digest_bytes(&file.source_hash)
                && (*state == STATE_PENDING || (regeneration && *state == STATE_DONE))
        })
        .map(|(id, _, _)| id))
}

fn verify_regeneration(
    transaction: &Transaction<'_>,
    batch: &VectorBatch,
    resources: &[ResourceChange],
    guard: &RegenerationGuard<'_>,
    setup: &VectorSetup,
    generation: u64,
    committed: u64,
) -> Result<u64> {
    ensure!(
        sequence(transaction)? == guard.sequence
            && generation == guard.generation
            && setup.pipeline == guard.work.pipeline_digest
            && batch.setup == *setup,
        StaleVectorRegeneration
    );
    let boundary = guard.work.regeneration_boundary(generation, committed)?;
    let manifest: Option<Vec<u8>> = transaction
        .query_row(
            "SELECT body FROM resources WHERE key=?1",
            [SEMANTIC_WORK_RESOURCE],
            |row| row.get(0),
        )
        .optional()?;
    ensure!(
        manifest.as_deref() == Some(guard.work.canonical_bytes()?.as_slice()),
        StaleVectorRegeneration
    );
    for file in &batch.files {
        ensure!(
            guard
                .work
                .authorizes(&file.path, digest_bytes(&file.source_hash))
                && vector_file_id(transaction, file, true)?.is_some()
                && !file.failed,
            StaleVectorRegeneration
        );
    }
    let keys: std::collections::BTreeSet<_> = batch
        .files
        .iter()
        .flat_map(|file| file.units.iter().map(|unit| unit.embedding_key))
        .collect();
    ensure!(
        batch.vectors.iter().all(|(key, _)| keys.contains(key)),
        StaleVectorRegeneration
    );
    let mut successors = resources
        .iter()
        .filter(|resource| resource.key == SEMANTIC_WORK_RESOURCE);
    let bytes = successors
        .next()
        .and_then(|resource| resource.body.as_deref())
        .ok_or(StaleVectorRegeneration)?;
    ensure!(successors.next().is_none(), StaleVectorRegeneration);
    let next = SemanticWork::from_bytes(bytes)?;
    let paths: std::collections::BTreeSet<_> =
        batch.files.iter().map(|file| file.path.as_str()).collect();
    ensure!(
        paths.len() == batch.files.len()
            && next.regeneration_job == guard.work.regeneration_job
            && next.recompute_boundary == guard.work.recompute_boundary
            && next.force_recompute
            && next.pipeline_digest == guard.work.pipeline_digest
            && next.selection_digest == guard.work.selection_digest
            && next.selected_artifacts == guard.work.selected_artifacts
            && next.pending.iter().eq(guard
                .work
                .pending
                .iter()
                .filter(|item| !paths.contains(item.path.as_str()))),
        StaleVectorRegeneration
    );
    Ok(boundary.first_id)
}

fn key_references_are_authorized(
    connection: &Connection,
    key: &Sha256Digest,
    work: &SemanticWork,
) -> Result<bool> {
    let mut references = connection.prepare_cached(
        "SELECT f.path,f.source_hash FROM units u JOIN files f ON f.id=u.file_id WHERE u.embedding_key=?1",
    )?;
    let mut rows = references.query([digest_bytes(key)])?;
    while let Some(row) = rows.next()? {
        if !work.authorizes(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_blob()?) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn apply_resource(transaction: &Transaction<'_>, resource: &ResourceChange) -> Result<()> {
    ensure!(
        resource.key != vector_retirement::KEY
            && !resource.key.is_empty()
            && resource.key.len() <= 256
            && resource
                .body
                .as_ref()
                .is_none_or(|body| body.len() <= MAX_RESOURCE_BYTES),
        "invalid index resource"
    );
    match &resource.body {
        Some(body) => transaction.execute(
            "INSERT INTO resources(key,body) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET body=excluded.body",
            params![resource.key, body],
        )?,
        None => transaction.execute("DELETE FROM resources WHERE key=?1", [&resource.key])?,
    };
    Ok(())
}

fn digest_bytes(digest: &Sha256Digest) -> &[u8] {
    digest.as_bytes().as_slice()
}

fn digest_from(bytes: Vec<u8>) -> Result<Sha256Digest> {
    Ok(Sha256Digest::from_bytes(bytes.try_into().map_err(
        |_| anyhow::anyhow!("stored digest has the wrong length"),
    )?))
}

pub(super) fn sequence(connection: &Connection) -> Result<u64> {
    Ok(u64::try_from(
        schema::meta_integer(connection, "sequence")?.context("index sequence missing")?,
    )?)
}

impl IndexWriter {
    /// Create an empty index in an existing, empty-of-index directory.
    pub fn create(directory: &Path) -> Result<Self> {
        let connection = schema::create(&directory.join(DATABASE_FILE))?;
        connection.execute_batch("BEGIN IMMEDIATE")?;
        schema::set_meta(&connection, "format", FORMAT)?;
        schema::set_meta(&connection, "sequence", 0i64)?;
        connection.execute_batch("COMMIT")?;
        Ok(Self {
            directory: directory.to_path_buf(),
            connection,
        })
    }

    pub fn open(directory: &Path) -> Result<Self> {
        let connection = schema::open_writer(&directory.join(DATABASE_FILE))?;
        Ok(Self {
            directory: directory.to_path_buf(),
            connection,
        })
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn sequence(&self) -> Result<u64> {
        sequence(&self.connection)
    }

    /// Publish one batch. Either all of it is visible to the next reader or none.
    pub fn apply(&mut self, batch: Batch) -> Result<Commit> {
        let mut previous: Option<&str> = None;
        for change in &batch.files {
            validate_path(change.path())?;
            ensure!(
                previous.is_none_or(|prior| prior < change.path()),
                "batch paths are unsorted or repeated"
            );
            previous = Some(change.path());
        }
        for resource in &batch.resources {
            ensure!(
                resource.key != vector_retirement::KEY
                    && !resource.key.is_empty()
                    && resource.key.len() <= 256
                    && resource
                        .body
                        .as_ref()
                        .is_none_or(|body| body.len() <= MAX_RESOURCE_BYTES),
                "invalid index resource"
            );
        }
        for (key, value) in &batch.meta {
            ensure!(
                !key.is_empty()
                    && key.len() <= 256
                    && !ENGINE_META_KEYS.contains(&key.as_str())
                    && value.len() <= MAX_METADATA_BYTES,
                "invalid index meta value"
            );
        }
        let publishes =
            !batch.files.is_empty() || !batch.resources.is_empty() || !batch.meta.is_empty();
        let transaction = self.connection.transaction()?;
        let next = sequence(&transaction)?
            .checked_add(u64::from(publishes))
            .context("index sequence overflow")?;
        let mut commit = Commit {
            sequence: next,
            files_changed: batch.files.len(),
            chunks_added: 0,
            payloads_written: 0,
        };
        // Remove every changed file first: a moved handle or payload may pass
        // from a later path to an earlier one within the same batch.
        let mut retired = Vec::new();
        for change in &batch.files {
            retired.extend(remove_file(&transaction, change.path())?);
        }
        for change in &batch.files {
            if let FileChange::Upsert(entry) = change {
                let (chunks, written) = insert_file(&transaction, entry, next)?;
                commit.chunks_added += chunks;
                commit.payloads_written += usize::from(written);
            }
        }
        for digest in retired {
            transaction.execute(
                "DELETE FROM payloads WHERE digest=?1 AND NOT EXISTS (SELECT 1 FROM files WHERE payload=?1)",
                [digest_bytes(&digest)],
            )?;
        }
        for (path, stat) in &batch.stats {
            validate_path(path)?;
            transaction.execute(
                "UPDATE files SET stat_size=?2, stat_modified_ns=?3, stat_file_id=?4 WHERE path=?1",
                params![
                    path,
                    i64::try_from(stat.size)?,
                    stat.modified_ns,
                    stat.file_id
                ],
            )?;
        }
        for resource in &batch.resources {
            apply_resource(&transaction, resource)?;
        }
        for (key, value) in &batch.meta {
            if key == crate::current::plain_writer::COLLECTION_STATE_KEY
                && let Some((setup, _, committed)) = vector_setup(&transaction)?
                && committed > 0
            {
                bind_vector_engine(&transaction, value, setup.pipeline, committed)?;
            }
            schema::set_meta(&transaction, key, value.as_slice())?;
        }
        if publishes {
            schema::set_meta(&transaction, "sequence", i64::try_from(next)?)?;
        }
        transaction.commit()?;
        Ok(commit)
    }

    /// Select the embedding pipeline. A different pipeline starts an empty
    /// vector generation and returns every file with vectors to pending.
    /// `None` turns vectors off and clears them.
    pub fn configure_vectors(&mut self, setup: Option<&VectorSetup>) -> Result<bool> {
        let current = vector_setup(&self.connection)?;
        if current.as_ref().map(|(setup, _, _)| setup) == setup {
            return Ok(false);
        }
        let generation = if setup.is_some() {
            vector_retirement::next_generation(
                &self.directory,
                current.as_ref().map(|(_, generation, _)| *generation),
            )?
        } else {
            0
        };
        if let Some(setup) = setup {
            VectorFile::create(&self.directory, generation, setup)?;
        }
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM units", [])?;
        transaction.execute("DELETE FROM vector_rows", [])?;
        transaction.execute(
            "DELETE FROM resources WHERE key=?1",
            [vector_retirement::KEY],
        )?;
        // A new generation has no producer until its first vector publication.
        transaction.execute("DELETE FROM meta WHERE key='vector_engine'", [])?;
        match setup {
            Some(setup) => {
                transaction.execute(
                    "UPDATE files SET vector_state=?1 WHERE vector_state IN (?2,?3)",
                    params![STATE_PENDING, STATE_DONE, STATE_FAILED],
                )?;
                schema::set_meta(
                    &transaction,
                    "vector_dimensions",
                    i64::from(setup.dimensions),
                )?;
                schema::set_meta(
                    &transaction,
                    "vector_pipeline",
                    digest_bytes(&setup.pipeline),
                )?;
                schema::set_meta(
                    &transaction,
                    "vector_generation",
                    i64::try_from(generation)?,
                )?;
                schema::set_meta(&transaction, "vector_rows", 0i64)?;
            }
            None => {
                transaction.execute("UPDATE files SET vector_state=?1", [STATE_NOT_SELECTED])?;
                for key in [
                    "vector_dimensions",
                    "vector_pipeline",
                    "vector_generation",
                    "vector_rows",
                ] {
                    transaction.execute("DELETE FROM meta WHERE key=?1", [key])?;
                }
            }
        }
        let next = sequence(&transaction)? + 1;
        schema::set_meta(&transaction, "sequence", i64::try_from(next)?)?;
        transaction.commit()?;
        Ok(true)
    }

    /// Store one embedded batch. New vectors reach the file and its disk
    /// before the transaction that makes them reachable commits.
    pub fn commit_vectors(&mut self, batch: VectorBatch) -> Result<VectorCommit> {
        self.commit_vectors_with_resources(batch, &[], None)
    }

    pub(crate) fn commit_vectors_with_resources(
        &mut self,
        batch: VectorBatch,
        resources: &[ResourceChange],
        regeneration: Option<RegenerationGuard<'_>>,
    ) -> Result<VectorCommit> {
        let transaction = self.connection.transaction()?;
        let configured = vector_setup(&transaction)?;
        let (setup, generation, committed) = match (configured, &regeneration) {
            (Some(configured), _) => configured,
            (None, Some(_)) => return Err(StaleVectorRegeneration.into()),
            (None, None) => anyhow::bail!("vectors are not configured"),
        };
        let recompute_from = regeneration
            .as_ref()
            .map(|guard| {
                verify_regeneration(
                    &transaction,
                    &batch,
                    resources,
                    guard,
                    &setup,
                    generation,
                    committed,
                )
            })
            .transpose()?;
        ensure!(
            setup == batch.setup,
            "vector batch was planned for another embedding pipeline"
        );
        // Collection publications bind their model and generation to the same
        // transaction as the new rows. The standalone index API has no collection.
        if let Some(bytes) = schema::meta_blob(
            &transaction,
            crate::current::plain_writer::COLLECTION_STATE_KEY,
        )? {
            bind_vector_engine(&transaction, &bytes, setup.pipeline, committed)?;
        }
        let mut fresh = Vec::new();
        let mut retired = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        {
            let mut known =
                transaction.prepare_cached("SELECT row FROM vector_rows WHERE embedding_key=?1")?;
            for (key, vector) in &batch.vectors {
                vectors::validate(vector, setup.dimensions)?;
                let row: Option<i64> = known
                    .query_row([digest_bytes(key)], |row| row.get(0))
                    .optional()?;
                let replace = match (row, recompute_from) {
                    (Some(row), Some(first)) => u64::try_from(row)? < first,
                    _ => false,
                };
                if !seen.insert(*key) {
                    continue;
                }
                if replace {
                    let guard = regeneration.as_ref().expect("regeneration selected");
                    ensure!(
                        key_references_are_authorized(&transaction, key, guard.work)?,
                        StaleVectorRegeneration
                    );
                    retired.push(u64::try_from(row.context("replaced vector row missing")?)?);
                }
                if row.is_none() || replace {
                    fresh.push((*key, vector.as_slice()));
                }
            }
        }
        vector_retirement::record(&transaction, generation, committed, retired)?;
        if !fresh.is_empty() {
            let mut file = VectorFile::open_append(&self.directory, generation, &setup, committed)?;
            file.write_rows(committed, fresh.iter().map(|(_, vector)| *vector))?;
            file.sync()?;
        }
        let next = sequence(&transaction)? + 1;
        for (offset, (key, _)) in fresh.iter().enumerate() {
            transaction.execute(
                "INSERT INTO vector_rows(embedding_key,row) VALUES(?1,?2)
                 ON CONFLICT(embedding_key) DO UPDATE SET row=excluded.row",
                params![digest_bytes(key), i64::try_from(committed + offset as u64)?],
            )?;
        }
        let mut result = VectorCommit {
            sequence: next,
            rows_added: fresh.len() as u64,
            files_done: 0,
            files_stale: 0,
        };
        for file in &batch.files {
            validate_path(&file.path)?;
            ensure!(
                file.units.len() <= MAX_UNITS_PER_FILE,
                "file has too many semantic units"
            );
            let row = vector_file_id(&transaction, file, regeneration.is_some())?;
            let Some(id) = row else {
                debug_assert!(regeneration.is_none());
                result.files_stale += 1;
                continue;
            };
            transaction.execute("DELETE FROM units WHERE file_id=?1", [id])?;
            for unit in &file.units {
                ensure!(
                    unit.members.len() <= MAX_RECORD_BYTES,
                    "semantic unit members exceed byte limit"
                );
                transaction.execute(
                    "INSERT INTO units(file_id,ordinal,embedding_key,members) VALUES(?1,?2,?3,?4)",
                    params![
                        id,
                        i64::from(unit.ordinal),
                        digest_bytes(&unit.embedding_key),
                        unit.members
                    ],
                )?;
            }
            transaction.execute(
                "UPDATE files SET vector_state=?2, changed_sequence=?3 WHERE id=?1",
                params![
                    id,
                    if file.failed {
                        STATE_FAILED
                    } else {
                        STATE_DONE
                    },
                    i64::try_from(next)?
                ],
            )?;
            result.files_done += 1;
        }
        ensure!(
            resources.is_empty() || result.files_stale == 0,
            "semantic work changed before its vector publication"
        );
        for resource in resources {
            apply_resource(&transaction, resource)?;
        }
        schema::set_meta(
            &transaction,
            "vector_rows",
            i64::try_from(committed + fresh.len() as u64)?,
        )?;
        schema::set_meta(&transaction, "sequence", i64::try_from(next)?)?;
        transaction.commit()?;
        Ok(result)
    }

    pub(crate) fn regeneration_key_is_covered(
        &self,
        key: &Sha256Digest,
        work: &SemanticWork,
    ) -> Result<bool> {
        key_references_are_authorized(&self.connection, key, work)
    }

    /// Count old canonical rows still referenced by eligible files after
    /// allowing for the replacements in the terminal transaction.
    pub(crate) fn unreplaced_rows(
        &self,
        before: u64,
        eligible: &std::collections::BTreeSet<String>,
        replacing: &[(Sha256Digest, Vec<f32>)],
    ) -> Result<usize> {
        let replacing: std::collections::BTreeSet<_> = replacing
            .iter()
            .map(|(key, _)| key.as_bytes().as_slice())
            .collect();
        let mut scan = self.connection.prepare(
            "SELECT v.row,v.embedding_key,f.path FROM vector_rows v
             JOIN units u ON u.embedding_key=v.embedding_key JOIN files f ON f.id=u.file_id
             WHERE v.row<?1 ORDER BY v.row",
        )?;
        let mut rows = scan.query([i64::try_from(before)?])?;
        let mut last = None;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            let position: i64 = row.get(0)?;
            if last != Some(position)
                && !replacing.contains(row.get_ref(1)?.as_blob()?)
                && eligible.contains(row.get_ref(2)?.as_str()?)
            {
                last = Some(position);
                count += 1;
            }
        }
        Ok(count)
    }

    /// The row a stored key occupies, if any.
    pub fn vector_row(&self, key: &Sha256Digest) -> Result<Option<u64>> {
        Ok(self
            .connection
            .query_row(
                "SELECT row FROM vector_rows WHERE embedding_key=?1",
                [digest_bytes(key)],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .map(u64::try_from)
            .transpose()?)
    }

    /// Run SQLite's own checks: the database and the lexical index.
    pub fn verify(&self) -> Result<()> {
        verify_database(&self.connection)
    }

    /// Check the selected publication under the caller's writer lock.
    pub(crate) fn verify_snapshot(directory: &Path, expected_sequence: u64) -> Result<u64> {
        let mut connection = schema::open_writer(&directory.join(DATABASE_FILE))?;
        let transaction = connection.transaction()?;
        ensure!(
            sequence(&transaction)? == expected_sequence,
            "index publication changed during Verify"
        );
        let format: Option<String> = transaction
            .query_row(
                "SELECT CAST(value AS TEXT) FROM meta WHERE key='format'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if format.as_deref() != Some(FORMAT) {
            return Err(crate::current::PrivateIntegrityFailure)
                .context("plain index format marker is missing or invalid");
        }
        verify_database(&transaction)?;
        let missing_payload: bool = transaction.query_row(
            "SELECT EXISTS (SELECT 1 FROM files f WHERE NOT EXISTS (
                SELECT 1 FROM payloads p WHERE p.digest=f.payload))",
            [],
            |row| row.get(0),
        )?;
        if missing_payload {
            return Err(crate::current::PrivateIntegrityFailure)
                .context("index payload row is missing");
        }
        let consistent: bool = transaction.query_row(
            "SELECT NOT EXISTS (
                SELECT 1 FROM chunks c WHERE NOT EXISTS (
                    SELECT 1 FROM files f WHERE f.id=c.file_id)
                UNION ALL
                SELECT 1 FROM selectors s WHERE NOT EXISTS (
                    SELECT 1 FROM files f WHERE f.id=s.file_id)
                UNION ALL
                SELECT 1 FROM handles h WHERE NOT EXISTS (
                    SELECT 1 FROM files f WHERE f.id=h.file_id)
                UNION ALL
                SELECT 1 FROM units u WHERE NOT EXISTS (
                    SELECT 1 FROM files f WHERE f.id=u.file_id)
                    OR NOT EXISTS (SELECT 1 FROM vector_rows v WHERE v.embedding_key=u.embedding_key)
            )
            AND (SELECT count(*) FROM fts)=(SELECT count(*) FROM chunks)
            AND (SELECT count(*) FROM fts JOIN chunks c ON c.id=fts.rowid)
                =(SELECT count(*) FROM chunks)",
            [],
            |row| row.get(0),
        )?;
        if !consistent {
            return Err(crate::current::PrivateIntegrityFailure)
                .context("plain index contains missing or unbound rows");
        }

        let setup = vector_setup(&transaction)?;
        let committed = setup.as_ref().map_or(0, |(_, _, rows)| *rows);
        vector_retirement::verify(
            &transaction,
            setup.as_ref().map(|(_, generation, _)| *generation),
            committed,
        )
        .context("plain index vector slots disagree with the committed extent")?;
        let tail = match setup {
            Some((setup, generation, rows)) => {
                vectors::verified_extent(directory, generation, &setup, rows, false)?
                    .uncommitted_bytes
            }
            None => 0,
        };
        transaction.rollback()?;
        Ok(tail)
    }

    /// Old generations stay on disk while a reader may still map them.
    pub(crate) fn reclaim_vector_slots<T>(
        directory: &Path,
        reserve: impl FnOnce(u64) -> Result<T>,
    ) -> Result<super::VectorSweep> {
        let mut connection = schema::open_writer(&directory.join(DATABASE_FILE))?;
        vector_retirement::reclaim(&mut connection, directory, reserve)
    }

    /// Caller holds the collection writer and exclusive reader gate.
    pub(crate) fn reclaim_obsolete_vector_generations(
        directory: &Path,
    ) -> Result<super::VectorSweep> {
        let connection = schema::open_writer(&directory.join(DATABASE_FILE))?;
        let keep = vector_setup(&connection)?.map(|(_, generation, _)| generation);
        vector_retirement::reap(directory, keep)
    }
}

fn verify_database(connection: &Connection) -> Result<()> {
    let result: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if result != "ok" {
        return Err(crate::current::PrivateIntegrityFailure)
            .context(format!("index database integrity check failed: {result}"));
    }
    connection
        .execute(
            "INSERT INTO fts(fts, rank) VALUES('integrity-check', 0)",
            [],
        )
        .context("lexical index integrity check failed")?;
    Ok(())
}

fn bind_vector_engine(
    tx: &Transaction<'_>,
    metadata: &[u8],
    pipeline: Sha256Digest,
    committed: u64,
) -> Result<()> {
    use crate::current::collection::CollectionState;
    let state = CollectionState::decode_canonical(metadata)?;
    let engine = state.vector_engine(pipeline)?;
    if committed > 0 {
        match schema::meta_blob(tx, "vector_engine")? {
            Some(previous) => ensure!(
                previous == engine.as_bytes(),
                "published vector engine differs from committed generation"
            ),
            None => {
                let bytes =
                    schema::meta_blob(tx, crate::current::plain_writer::COLLECTION_STATE_KEY)?
                        .context("committed vectors lack a previous model reference")?;
                let prior = CollectionState::decode_canonical(&bytes)?;
                ensure!(
                    prior.version == 1
                        && prior.vector_engine(pipeline)? == airk_core::embedding::WORD_ENGINE_ID
                        && engine == airk_core::embedding::WORD_ENGINE_ID,
                    "committed vectors lack an engine marker"
                );
            }
        }
    }
    schema::set_meta(tx, "vector_engine", engine.as_bytes())
}

pub(super) fn vector_setup(connection: &Connection) -> Result<Option<(VectorSetup, u64, u64)>> {
    let Some(dimensions) = schema::meta_integer(connection, "vector_dimensions")? else {
        let orphaned: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key IN ('vector_pipeline','vector_rows','vector_engine'))
                OR EXISTS(SELECT 1 FROM vector_rows)",
            [], |row| row.get(0),
        )?;
        ensure!(!orphaned, "vector publication lacks dimensions");
        return Ok(None);
    };
    let pipeline = digest_from(
        schema::meta_blob(connection, "vector_pipeline")?.context("vector pipeline missing")?,
    )?;
    let generation = schema::meta_integer(connection, "vector_generation")?
        .context("vector generation missing")?;
    let rows =
        schema::meta_integer(connection, "vector_rows")?.context("vector row count missing")?;
    let out_of_range: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM vector_rows WHERE row<0) OR EXISTS(SELECT 1 FROM vector_rows WHERE row>=?1)", [rows], |row| row.get(0),
    )?;
    ensure!(
        !out_of_range,
        "vector mapping exceeds the committed generation"
    );
    Ok(Some((
        VectorSetup {
            dimensions: u32::try_from(dimensions)?,
            pipeline,
        },
        u64::try_from(generation)?,
        u64::try_from(rows)?,
    )))
}

/// Delete a file's rows; return its old payload digest for reclamation.
fn remove_file(transaction: &Transaction<'_>, path: &str) -> Result<Option<Sha256Digest>> {
    let row: Option<(i64, Vec<u8>)> = transaction
        .query_row(
            "SELECT id,payload FROM files WHERE path=?1",
            [path],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((id, payload)) = row else {
        return Ok(None);
    };
    transaction.execute(
        "DELETE FROM fts WHERE rowid IN (SELECT id FROM chunks WHERE file_id=?1)",
        [id],
    )?;
    for table in ["chunks", "selectors", "handles", "units"] {
        transaction.execute(&format!("DELETE FROM {table} WHERE file_id=?1"), [id])?;
    }
    transaction.execute("DELETE FROM files WHERE id=?1", [id])?;
    Ok(Some(digest_from(payload)?))
}

/// Insert one file; return its chunk count and whether its payload was new.
fn insert_file(
    transaction: &Transaction<'_>,
    entry: &FileEntry,
    sequence: u64,
) -> Result<(u64, bool)> {
    ensure!(
        entry.record.len() <= MAX_RECORD_BYTES && entry.metadata.len() <= MAX_METADATA_BYTES,
        "file record or metadata exceeds byte limit"
    );
    ensure!(
        entry.chunks.len() <= MAX_CHUNKS_PER_FILE
            && entry.selectors.len() <= MAX_SELECTORS_PER_FILE,
        "file has too many chunks or selectors"
    );
    let written = transaction.execute(
        "INSERT OR IGNORE INTO payloads(digest,raw_bytes,encoding,body) VALUES(?1,?2,?3,?4)",
        params![
            digest_bytes(&entry.payload.digest),
            i64::try_from(entry.payload.raw_bytes)?,
            entry.payload.encoding,
            entry.payload.body
        ],
    )? == 1;
    let stat = entry.stat.as_ref();
    transaction.execute(
        "INSERT INTO files(path,source_hash,language,record,metadata,payload,stat_size,stat_modified_ns,stat_file_id,vector_state,changed_sequence)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![
            entry.path,
            digest_bytes(&entry.source_hash),
            entry.language,
            entry.record,
            entry.metadata,
            digest_bytes(&entry.payload.digest),
            stat.map(|stat| i64::try_from(stat.size)).transpose()?,
            stat.map(|stat| stat.modified_ns),
            stat.map(|stat| stat.file_id.as_slice()),
            if entry.vector_pending { STATE_PENDING } else { STATE_NOT_SELECTED },
            i64::try_from(sequence)?
        ],
    )?;
    let id = transaction.last_insert_rowid();
    let mut chunk = transaction.prepare_cached(
        "INSERT INTO chunks(file_id,ordinal,stable_id,citation) VALUES(?1,?2,?3,?4)",
    )?;
    let mut lexical = transaction.prepare_cached("INSERT INTO fts(rowid,terms) VALUES(?1,?2)")?;
    for (ordinal, entry) in entry.chunks.iter().enumerate() {
        chunk.execute(params![
            id,
            i64::try_from(ordinal)?,
            digest_bytes(&entry.stable_id),
            entry.citation
        ])?;
        lexical.execute(params![transaction.last_insert_rowid(), entry.terms])?;
    }
    let mut selector = transaction
        .prepare_cached("INSERT OR IGNORE INTO selectors(kind,value,file_id) VALUES(?1,?2,?3)")?;
    for item in &entry.selectors {
        selector.execute(params![item.kind as u8, item.value, id])?;
    }
    let mut handle =
        transaction.prepare_cached("INSERT INTO handles(kind,value,file_id) VALUES(?1,?2,?3)")?;
    for item in &entry.handles {
        handle
            .execute(params![item.kind as u8, item.value, id])
            .context("index handle is already bound to another file")?;
    }
    Ok((entry.chunks.len() as u64, written))
}

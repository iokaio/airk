// SPDX-License-Identifier: Apache-2.0
//! The single writer of one plain index: one SQLite transaction per batch.
use super::{
    DATABASE_FILE, FORMAT, FileChange, FileEntry, FileStat, MAX_METADATA_BYTES, MAX_RECORD_BYTES,
    MAX_REFUSALS, MAX_RESOURCE_BYTES, Refusal, ResourceChange, schema, validate_path,
};
use airk_core::identity::Sha256Digest;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::path::{Path, PathBuf};

/// Citation units of one file; the old store allowed the same number.
pub const MAX_CHUNKS_PER_FILE: usize = 8192;
pub const MAX_SELECTORS_PER_FILE: usize = 65_536;
/// One base publication: changed files, stat refreshes and resources, in one
/// transaction.
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub files: Vec<FileChange>,
    /// Observed values of stored files, written after `files`; `None` clears
    /// them. A path without a `files` row is ignored. No new sequence on their
    /// own.
    pub stats: Vec<(String, Option<FileStat>)>,
    /// Remembered refusals to write (`Some`) or forget (`None`), by sorted
    /// path. No new sequence on their own.
    pub refusals: Vec<(String, Option<Refusal>)>,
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

/// What a scan records beside the publication it confirmed, without creating
/// another one: caller meta values, observed file values and refusals.
#[derive(Clone, Debug, Default)]
pub struct Recorded {
    pub meta: Vec<(String, Vec<u8>)>,
    pub stats: Vec<(String, Option<FileStat>)>,
    pub refusals: Vec<(String, Option<Refusal>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchProgress {
    /// Bounded group of existing files removed inside the open transaction.
    FilesRemoved(u64),
    /// Bounded group of deduplicated retired payloads checked inside the open
    /// transaction (whether or not each payload was unreferenced and deleted).
    /// Never double-counts removed files.
    PayloadsChecked(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub sequence: u64,
    pub files_changed: usize,
    pub chunks_added: u64,
    pub payloads_written: usize,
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
        checkpoint: impl Fn() -> Result<()>,
    ) -> Result<u64> {
        Self::restore_fts(
            &self.directory,
            proposal,
            FtsPublication::Detached,
            checkpoint,
            |_, _| unreachable!("detached repair uses the raw source"),
        )
    }

    /// Repair one derived row under the Current owner's checked writer permit.
    /// The detached unit fixture uses its entire raw source as the only chunk.
    pub(crate) fn restore_fts(
        directory: &Path,
        proposal: &FtsRestore<'_>,
        publication: FtsPublication<'_>,
        checkpoint: impl Fn() -> Result<()>,
        current_chunk_terms: impl FnOnce(&[u8], &[u8]) -> Result<String>,
    ) -> Result<u64> {
        use crate::current::{lexical, plain_writer};
        use sha2::{Digest, Sha256};

        const MAX_BYTES: usize = FTS_RESTORE_MAX_BYTES;

        checkpoint()?;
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
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        checkpoint()?;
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
        checkpoint()?;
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
        checkpoint()?;
        transaction.commit()?;
        Ok(next)
    }
}

fn apply_resource(transaction: &Connection, resource: &ResourceChange) -> Result<()> {
    ensure!(
        !resource.key.is_empty()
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

fn validate_meta(key: &str, value: &[u8]) -> Result<()> {
    ensure!(
        !key.is_empty()
            && key.len() <= 256
            && !ENGINE_META_KEYS.contains(&key)
            && value.len() <= MAX_METADATA_BYTES,
        "invalid index meta value"
    );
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
        self.apply_with_progress(batch, |_| Ok(()))
    }

    /// Publish one batch, calling `on_progress` after each bounded group of
    /// removed files and reclaimed payloads inside the open transaction.
    /// Returning an error rolls the transaction back cleanly without advancing
    /// the publication sequence.
    pub fn apply_with_progress(
        &mut self,
        batch: Batch,
        mut on_progress: impl FnMut(BatchProgress) -> Result<()>,
    ) -> Result<Commit> {
        validate_batch(&batch)?;
        let publishes =
            !batch.files.is_empty() || !batch.resources.is_empty() || !batch.meta.is_empty();
        let transaction = self.connection.transaction()?;
        let next = sequence(&transaction)?
            .checked_add(u64::from(publishes))
            .context("index sequence overflow")?;
        let commit = write_batch(&transaction, &batch, next, &mut on_progress)?;
        if publishes {
            schema::set_meta(&transaction, "sequence", i64::try_from(next)?)?;
        }
        transaction.commit()?;
        Ok(commit)
    }

    /// Write caller meta values, file values and refusals beside the
    /// committed publication `sequence`, in one transaction, without creating
    /// another publication. Open readers keep the values of their snapshot.
    pub fn record(&mut self, expected: u64, recorded: &Recorded) -> Result<()> {
        for (key, value) in &recorded.meta {
            validate_meta(key, value)?;
        }
        validate_observed(&recorded.stats, &recorded.refusals)?;
        let transaction = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        ensure!(
            sequence(&transaction)? == expected,
            "index publication moved before its annotation"
        );
        write_observed(&transaction, &recorded.stats, &recorded.refusals)?;
        for (key, value) in &recorded.meta {
            schema::set_meta(&transaction, key, value.as_slice())?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Run SQLite's own checks: the database and the lexical index.
    pub fn verify(&self) -> Result<()> {
        verify_database(&self.connection)
    }

    /// Check the selected publication under the caller's writer lock.
    #[cfg(test)]
    pub(crate) fn verify_snapshot(directory: &Path, expected_sequence: u64) -> Result<u64> {
        Self::verify_snapshot_with_stop(directory, expected_sequence, || false)
    }

    /// Check the selected publication under the caller's writer lock, polling
    /// `should_stop` via SQLite's progress handler so long integrity checks
    /// interrupt promptly at a safe point.
    pub(crate) fn verify_snapshot_with_stop<F>(
        directory: &Path,
        expected_sequence: u64,
        should_stop: F,
    ) -> Result<u64>
    where
        F: FnMut() -> bool + Send + 'static,
    {
        let mut connection = schema::open_writer(&directory.join(DATABASE_FILE))?;
        connection.progress_handler(1024, Some(should_stop))?;
        let outcome = (|| -> Result<u64> {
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

            transaction.rollback()?;
            Ok(0)
        })();
        let _ = connection.progress_handler(0, None::<fn() -> bool>);
        outcome
    }
}

#[cfg(any(test, feature = "test-support"))]
pub type VerifySqlHook = std::sync::Arc<dyn Fn(&Connection) -> Result<()> + Send + Sync>;

#[cfg(any(test, feature = "test-support"))]
static VERIFY_SQL_HOOK: std::sync::Mutex<Option<VerifySqlHook>> = std::sync::Mutex::new(None);

/// Test-only seam: run a SQL step on the live `verify_snapshot` connection
/// while its SQLite `progress_handler` is active (e.g. to hold a check inside
/// the SQLite integrity step until cancellation interrupts it).
#[cfg(any(test, feature = "test-support"))]
pub fn set_verify_snapshot_sql_hook(hook: Option<VerifySqlHook>) {
    if let Ok(mut slot) = VERIFY_SQL_HOOK.lock() {
        *slot = hook;
    }
}

#[cfg(all(debug_assertions, feature = "test-support"))]
fn verify_snapshot_test_rendezvous(connection: &Connection) -> Result<()> {
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, SocketAddrV4, TcpStream},
        time::Duration,
    };

    let Some(port) = std::env::var("AIRK_TEST_VERIFY_RENDEZVOUS_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
    else {
        return Ok(());
    };
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let limit = Duration::from_secs(10);
    if let Ok(mut stream) = TcpStream::connect_timeout(&address.into(), limit)
        && stream.set_read_timeout(Some(limit)).is_ok()
        && stream.set_write_timeout(Some(limit)).is_ok()
        && stream.write_all(b"v").is_ok()
    {
        let mut command = [0u8; 1];
        if stream.read_exact(&mut command).is_ok() && command[0] == b'h' {
            // Hold inside SQLite so only the active progress_handler can interrupt it.
            let _count: i64 = connection.query_row(
                "WITH RECURSIVE cnt(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM cnt WHERE x < 500000000) SELECT count(*) FROM cnt",
                [],
                |row| row.get(0),
            )?;
        }
    }
    Ok(())
}

fn verify_database(connection: &Connection) -> Result<()> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(hook) = VERIFY_SQL_HOOK.lock().ok().and_then(|slot| slot.clone()) {
        hook(connection)?;
    }
    #[cfg(all(debug_assertions, feature = "test-support"))]
    verify_snapshot_test_rendezvous(connection)?;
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

/// The WAL file size that SQLite aims for when it can reset the log after a
/// stage. An older reader prevents the reset, so this is no limit.
const STAGE_WAL_RETAINED_BYTES: u64 = 64 << 20;

/// One publication assembled from several bounded batches in one open write
/// transaction. Readers keep the previous publication until `commit`; dropping
/// the stage, or a crash, leaves it exactly as it was.
///
/// SQLite spills changed pages beyond the connection's page cache to the WAL and
/// cannot checkpoint them before the commit. The WAL holds at most one copy of each page that
/// the publication changes, plus the batches' own rewrites of spilled pages.
pub struct IndexStage {
    reader: super::IndexReader,
    next: u64,
    intact: bool,
}

impl IndexStage {
    pub fn begin(directory: &Path) -> Result<Self> {
        let connection = schema::open_writer(&directory.join(DATABASE_FILE))?;
        connection.execute_batch(&format!(
            "PRAGMA journal_size_limit={STAGE_WAL_RETAINED_BYTES}; BEGIN IMMEDIATE"
        ))?;
        let reader = super::IndexReader::within(connection)?;
        let next = reader
            .sequence()
            .checked_add(1)
            .context("index sequence overflow")?;
        Ok(Self {
            reader,
            next,
            intact: true,
        })
    }

    /// Reads that include every staged batch. `sequence` is still the
    /// committed publication.
    pub fn reader(&self) -> &super::IndexReader {
        &self.reader
    }

    /// Add one batch. A failed batch spoils the stage, which then cannot commit.
    pub fn apply(&mut self, batch: &Batch) -> Result<Commit> {
        ensure!(self.intact, "staged index publication already failed");
        validate_batch(batch)?;
        self.intact = false;
        let commit = write_batch(self.reader.connection(), batch, self.next, &mut |_| Ok(()))?;
        self.intact = true;
        Ok(commit)
    }

    /// Make every staged batch visible at once, as one publication.
    pub fn commit(self) -> Result<u64> {
        ensure!(self.intact, "staged index publication already failed");
        let connection = self.reader.connection();
        schema::set_meta(connection, "sequence", i64::try_from(self.next)?)?;
        connection.execute_batch("COMMIT")?;
        Ok(self.next)
    }
}

fn validate_batch(batch: &Batch) -> Result<()> {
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
            !resource.key.is_empty()
                && resource.key.len() <= 256
                && resource
                    .body
                    .as_ref()
                    .is_none_or(|body| body.len() <= MAX_RESOURCE_BYTES),
            "invalid index resource"
        );
    }
    for (key, value) in &batch.meta {
        validate_meta(key, value)?;
    }
    validate_observed(&batch.stats, &batch.refusals)
}

fn validate_observed(
    stats: &[(String, Option<FileStat>)],
    refusals: &[(String, Option<Refusal>)],
) -> Result<()> {
    for (path, stat) in stats {
        validate_path(path)?;
        if let Some(stat) = stat {
            stat.validate()?;
        }
    }
    ensure!(
        refusals.len() <= MAX_REFUSALS,
        "too many remembered refusals"
    );
    let mut previous: Option<&str> = None;
    for (path, refusal) in refusals {
        validate_path(path)?;
        ensure!(
            previous.is_none_or(|prior| prior < path.as_str()),
            "refusal paths are unsorted or repeated"
        );
        previous = Some(path);
        if let Some(refusal) = refusal {
            refusal.validate()?;
        }
    }
    Ok(())
}

pub(super) const SQL_UPDATE_FILE_STATS: &str = "UPDATE files SET stat_size=?2, stat_modified_ns=?3, stat_changed_ns=?4, stat_file_id=?5, stat_rules=?6
         WHERE path=?1 AND (stat_size IS NOT ?2 OR stat_modified_ns IS NOT ?3
           OR stat_changed_ns IS NOT ?4 OR stat_file_id IS NOT ?5 OR stat_rules IS NOT ?6)";
pub(super) const SQL_DELETE_REFUSAL: &str = "DELETE FROM refusals WHERE path=?1";
pub(super) const SQL_UPSERT_REFUSAL: &str = "INSERT INTO refusals(path,cause,reason,stat_size,stat_modified_ns,stat_changed_ns,stat_file_id,stat_rules)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(path) DO UPDATE SET cause=excluded.cause, reason=excluded.reason,
           stat_size=excluded.stat_size, stat_modified_ns=excluded.stat_modified_ns,
           stat_changed_ns=excluded.stat_changed_ns, stat_file_id=excluded.stat_file_id,
           stat_rules=excluded.stat_rules
         WHERE cause IS NOT excluded.cause OR reason IS NOT excluded.reason
           OR stat_size IS NOT excluded.stat_size OR stat_modified_ns IS NOT excluded.stat_modified_ns
           OR stat_changed_ns IS NOT excluded.stat_changed_ns OR stat_file_id IS NOT excluded.stat_file_id
           OR stat_rules IS NOT excluded.stat_rules";
pub(super) const SQL_DELETE_UNREFERENCED_PAYLOAD: &str =
    "DELETE FROM payloads WHERE digest=?1 AND NOT EXISTS (SELECT 1 FROM files WHERE payload=?1)";
pub(super) const SQL_FIND_FILE_FOR_REMOVAL: &str = "SELECT id,payload FROM files WHERE path=?1";
pub(super) const SQL_SELECT_FILE_CHUNK_IDS: &str = "SELECT id FROM chunks WHERE file_id=?1";
pub(super) const SQL_DELETE_FTS_BY_ROWID: &str = "DELETE FROM fts WHERE rowid=?1";
pub(super) const SQL_DELETE_CHUNKS_BY_FILE: &str = "DELETE FROM chunks WHERE file_id=?1";
pub(super) const SQL_DELETE_SELECTORS_BY_FILE: &str = "DELETE FROM selectors WHERE file_id=?1";
pub(super) const SQL_DELETE_HANDLES_BY_FILE: &str = "DELETE FROM handles WHERE file_id=?1";
pub(super) const SQL_DELETE_FILE_BY_ID: &str = "DELETE FROM files WHERE id=?1";

/// Observed values update stored files, then refusals are written or
/// forgotten. A row whose values are already stored is left untouched, so
/// the transaction writes only what changed.
fn write_observed(
    transaction: &Connection,
    stats: &[(String, Option<FileStat>)],
    refusals: &[(String, Option<Refusal>)],
) -> Result<()> {
    let mut update = transaction.prepare_cached(SQL_UPDATE_FILE_STATS)?;
    for (path, stat) in stats {
        update.execute(params![
            path,
            stat.as_ref()
                .map(|stat| i64::try_from(stat.size))
                .transpose()?,
            stat.as_ref().map(|stat| stat.modified_ns),
            stat.as_ref().map(|stat| stat.changed_ns),
            stat.as_ref().map(|stat| stat.file_id.as_slice()),
            stat.as_ref().map(|stat| digest_bytes(&stat.rules)),
        ])?;
    }
    if refusals.is_empty() {
        return Ok(());
    }
    let mut forget = transaction.prepare_cached(SQL_DELETE_REFUSAL)?;
    let mut remember = transaction.prepare_cached(SQL_UPSERT_REFUSAL)?;
    for (path, refusal) in refusals {
        match refusal {
            None => {
                forget.execute([path])?;
            }
            Some(refusal) => {
                remember.execute(params![
                    path,
                    refusal.cause,
                    refusal.reason,
                    i64::try_from(refusal.stat.size)?,
                    refusal.stat.modified_ns,
                    refusal.stat.changed_ns,
                    refusal.stat.file_id,
                    digest_bytes(&refusal.stat.rules),
                ])?;
            }
        }
    }
    let count: i64 =
        transaction.query_row("SELECT count(*) FROM refusals", [], |row| row.get(0))?;
    ensure!(
        usize::try_from(count)? <= MAX_REFUSALS,
        "too many remembered refusals"
    );
    Ok(())
}

/// Write one validated batch inside the caller's transaction.
fn write_batch(
    transaction: &Connection,
    batch: &Batch,
    next: u64,
    on_progress: &mut dyn FnMut(BatchProgress) -> Result<()>,
) -> Result<Commit> {
    const REMOVE_PROGRESS_BATCH: u64 = 32;
    let mut commit = Commit {
        sequence: next,
        files_changed: batch.files.len(),
        chunks_added: 0,
        payloads_written: 0,
    };
    // Remove every changed file first: a moved handle or payload may pass
    // from a later path to an earlier one within the same batch.
    let mut retired = Vec::new();
    let mut retired_seen = std::collections::HashSet::new();
    let mut removed_since_report = 0u64;
    for change in &batch.files {
        if let Some(digest) = remove_file(transaction, change.path())? {
            if retired_seen.insert(digest) {
                retired.push(digest);
            }
            removed_since_report += 1;
            if removed_since_report >= REMOVE_PROGRESS_BATCH {
                on_progress(BatchProgress::FilesRemoved(removed_since_report))?;
                removed_since_report = 0;
            }
        }
    }
    if removed_since_report > 0 {
        on_progress(BatchProgress::FilesRemoved(removed_since_report))?;
    }
    for change in &batch.files {
        if let FileChange::Upsert(entry) = change {
            let (chunks, written) = insert_file(transaction, entry, next)?;
            commit.chunks_added += chunks;
            commit.payloads_written += usize::from(written);
        }
    }
    if !retired.is_empty() {
        const PAYLOAD_PROGRESS_BATCH: u64 = 32;
        let mut delete_payload = transaction.prepare_cached(SQL_DELETE_UNREFERENCED_PAYLOAD)?;
        let mut checked_since_report = 0u64;
        for digest in retired {
            delete_payload.execute([digest_bytes(&digest)])?;
            checked_since_report += 1;
            if checked_since_report >= PAYLOAD_PROGRESS_BATCH {
                on_progress(BatchProgress::PayloadsChecked(checked_since_report))?;
                checked_since_report = 0;
            }
        }
        if checked_since_report > 0 {
            on_progress(BatchProgress::PayloadsChecked(checked_since_report))?;
        }
    }
    write_observed(transaction, &batch.stats, &batch.refusals)?;
    for resource in &batch.resources {
        apply_resource(transaction, resource)?;
    }
    for (key, value) in &batch.meta {
        schema::set_meta(transaction, key, value.as_slice())?;
    }
    Ok(commit)
}

/// Delete a file's rows; return its old payload digest for reclamation.
fn remove_file(transaction: &Connection, path: &str) -> Result<Option<Sha256Digest>> {
    let mut find_file = transaction.prepare_cached(SQL_FIND_FILE_FOR_REMOVAL)?;
    let row: Option<(i64, Vec<u8>)> = find_file
        .query_row([path], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((id, payload)) = row else {
        return Ok(None);
    };
    // Look up each chunk rowid through the covering `chunks(file_id, ordinal)`
    // index and delete from FTS5 by exact `rowid=?1`. `DELETE FROM fts WHERE
    // rowid IN (subquery)` is a multi-row virtual-table write, so SQLite opens
    // a statement savepoint (`usesStmtJournal=1`) and flushes FTS5 to disk for
    // every removed file; single-row `WHERE rowid=?1` keeps FTS5 buffered until
    // commit.
    let mut chunk_ids = Vec::new();
    {
        let mut select_chunks = transaction.prepare_cached(SQL_SELECT_FILE_CHUNK_IDS)?;
        let mut rows = select_chunks.query([id])?;
        while let Some(row) = rows.next()? {
            chunk_ids.push(row.get::<_, i64>(0)?);
        }
    }
    if !chunk_ids.is_empty() {
        let mut delete_fts = transaction.prepare_cached(SQL_DELETE_FTS_BY_ROWID)?;
        for chunk_id in chunk_ids {
            delete_fts.execute([chunk_id])?;
        }
    }
    transaction
        .prepare_cached(SQL_DELETE_CHUNKS_BY_FILE)?
        .execute([id])?;
    transaction
        .prepare_cached(SQL_DELETE_SELECTORS_BY_FILE)?
        .execute([id])?;
    transaction
        .prepare_cached(SQL_DELETE_HANDLES_BY_FILE)?
        .execute([id])?;
    transaction
        .prepare_cached(SQL_DELETE_FILE_BY_ID)?
        .execute([id])?;
    Ok(Some(digest_from(payload)?))
}

/// Insert one file; return its chunk count and whether its payload was new.
fn insert_file(transaction: &Connection, entry: &FileEntry, sequence: u64) -> Result<(u64, bool)> {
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
    if let Some(stat) = stat {
        stat.validate()?;
    }
    transaction.execute(
        "INSERT INTO files(path,source_hash,language,record,metadata,payload,stat_size,stat_modified_ns,stat_changed_ns,stat_file_id,stat_rules,changed_sequence)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![
            entry.path,
            digest_bytes(&entry.source_hash),
            entry.language,
            entry.record,
            entry.metadata,
            digest_bytes(&entry.payload.digest),
            stat.map(|stat| i64::try_from(stat.size)).transpose()?,
            stat.map(|stat| stat.modified_ns),
            stat.map(|stat| stat.changed_ns),
            stat.map(|stat| stat.file_id.as_slice()),
            stat.map(|stat| digest_bytes(&stat.rules)),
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

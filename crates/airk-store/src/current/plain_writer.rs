// SPDX-License-Identifier: Apache-2.0
//! The write side of the current index over the plain store (`crate::index`).
//!
//! It follows "Mapping of the current index" in `index/CONTRACT.md`: the
//! existing current types (`CapturedInput`, `InventoryFile`, `Citation`,
//! `CollectionState`, resources) are written into the plain tables, one SQLite
//! transaction per batch. There is no Merkle map, journal, object file, grant
//! or reclamation; extraction payloads travel with the batch in memory.
use super::{
    CapturedInput, CurrentScope, CurrentToken,
    collection::{CollectionConfiguration, CollectionPlan, CollectionState},
    file_checks::{ObservedFiles, StoredFiles},
    lexical, postings,
};
use crate::{
    FileStore, WriterLock,
    index::{
        self, Batch, BatchProgress, ChunkEntry, EncodedPayload, FileChange, FileEntry, Handle,
        HandleKind, IndexReader, IndexStage, IndexWriter, PathLookup, ResourceChange,
    },
    quota::{Quota, Reservation},
};
use airk_core::{
    Artifact, ArtifactRef, Citation,
    extraction::{ExtractionPayload, ExtractionProfile},
    identity::{RevisionToken, Sha256Digest},
    index_freshness::{ReconciledScan, Reconciliation},
    publication::InventoryFile,
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, path::Path};

pub use super::plain::{
    COLLECTION_STATE_KEY, LEXICAL_COMMIT_KEY, RECONCILIATION_KEY, SCOPE_KEY, lexical_commit,
};
/// Size cap of one collection's plain index (D8).
pub const MAX_INDEX_BYTES: u64 = 1 << 40;

/// Bound of payloads producers stage for the next publication, per process.
const MAX_STAGED_PAYLOAD_BYTES: usize = 1 << 30;
static STAGED_PAYLOADS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<Sha256Digest, Vec<u8>>>,
> = std::sync::LazyLock::new(Default::default);

/// Stage a producer's payload (its raw JSON bytes) for the next publication
/// that upserts a record naming its digest. Keyed by content digest.
pub fn stage_payload(raw: Vec<u8>) -> Result<Sha256Digest> {
    let encoded = EncodedPayload::encode(&raw)?;
    let mut staged = STAGED_PAYLOADS
        .lock()
        .map_err(|_| anyhow::anyhow!("staged payloads poisoned"))?;
    let total: usize = staged.values().map(Vec::len).sum();
    if total.saturating_add(raw.len()) > MAX_STAGED_PAYLOAD_BYTES {
        staged.clear();
    }
    staged.insert(encoded.digest, raw);
    Ok(encoded.digest)
}

fn take_staged_payload(digest: &Sha256Digest) -> Result<Option<Vec<u8>>> {
    Ok(STAGED_PAYLOADS
        .lock()
        .map_err(|_| anyhow::anyhow!("staged payloads poisoned"))?
        .remove(digest))
}

/// Whether `directory` holds a plain index (the engine's format check), as
/// opposed to the 1.1 SQLite store that used the same file name.
pub fn is_plain_index(directory: &Path) -> bool {
    directory.join(index::DATABASE_FILE).is_file() && IndexReader::open(directory).is_ok()
}

/// The token of one plain publication; the reader's `CurrentHead::token`
/// uses the same digest (`plain::head_digest`).
pub fn plain_token(scope: &CurrentScope, sequence: u64) -> CurrentToken {
    CurrentToken {
        incarnation: scope.incarnation,
        sequence,
        digest: super::plain::head_digest(scope, sequence),
    }
}

fn revision(token: CurrentToken) -> RevisionToken {
    RevisionToken {
        incarnation: token.incarnation,
        generation: token.sequence,
        revision: token.digest,
    }
}

/// The plain index ran out of room (D8). The batch was not written.
#[derive(Clone, Copy, Debug)]
pub struct IndexSizeCap {
    pub index_bytes: u64,
    pub cap_bytes: u64,
}
impl std::fmt::Display for IndexSizeCap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "index size cap reached: {} bytes stored, cap {} bytes",
            self.index_bytes, self.cap_bytes
        )
    }
}
impl std::error::Error for IndexSizeCap {}

/// One file's extraction as the batch carries it: the materialized artifact
/// (chunks and facts), the path-free payload and its stored encoding.
pub struct CapturedPayload {
    pub artifact: Artifact,
    pub payload: ExtractionPayload,
    pub encoded: EncodedPayload,
}

impl CapturedPayload {
    /// Capture a fresh extraction. Returns the compact artifact that becomes
    /// the file record; nothing is written until the batch is applied.
    pub fn capture(
        artifact: &Artifact,
        payload: &ExtractionPayload,
        profile: &ExtractionProfile,
    ) -> Result<(Artifact, Self)> {
        let _stage = airk_core::stage_timing::scope("blob.retain");
        profile.identity()?;
        let bytes = serde_json::to_vec(payload)?;
        let encoded = EncodedPayload::encode(&bytes)?;
        let mut compact = artifact.clone();
        compact.retained = Some(compact_reference(artifact, &encoded, profile));
        compact.chunks.clear();
        compact.facts.clear();
        let mut full = artifact.clone();
        full.retained = compact.retained.clone();
        Ok((
            compact,
            Self {
                artifact: full,
                payload: payload.clone(),
                encoded,
            },
        ))
    }

    /// Rebuild the batch form of a stored payload for a compact record.
    pub fn from_stored(compact: &Artifact, raw: Vec<u8>) -> Result<Self> {
        let retained = compact
            .retained
            .as_ref()
            .context("stored record has no extraction reference")?;
        let profile = retained
            .profile
            .as_ref()
            .context("stored record has no extraction profile; rebuild the index")?;
        let payload: ExtractionPayload = serde_json::from_slice(&raw)?;
        let encoded = EncodedPayload::encode(&raw)?;
        ensure!(
            encoded.digest == retained.object.parse::<Sha256Digest>()?,
            "stored payload differs from its record"
        );
        let mut artifact = airk_core::binding::bind_payload(
            &payload,
            profile,
            airk_core::binding::ArtifactBinding {
                path: &compact.path,
                source_hash: compact.content_hash.parse()?,
                source_bytes: compact.bytes,
            },
        )?;
        artifact.retained = compact.retained.clone();
        Ok(Self {
            artifact,
            payload,
            encoded,
        })
    }

    /// Indexed lines as the old store counted them: for a UTF-8 file of
    /// extraction contract 2 the lines of its source (the payload text).
    pub fn indexed_lines(&self) -> usize {
        let profile = self
            .artifact
            .retained
            .as_ref()
            .and_then(|retained| retained.profile.as_ref());
        if profile.is_some_and(|p| p.contract_version == 2)
            && self.artifact.extraction_method == "utf8"
        {
            let text = self.payload.text.as_bytes();
            text.iter().filter(|byte| **byte == b'\n').count()
                + usize::from(text.last().is_some_and(|byte| *byte != b'\n'))
        } else {
            self.artifact
                .chunks
                .iter()
                .map(|chunk| chunk.end_line)
                .max()
                .unwrap_or(0)
        }
    }
}

fn compact_reference(
    artifact: &Artifact,
    encoded: &EncodedPayload,
    profile: &ExtractionProfile,
) -> ArtifactRef {
    ArtifactRef {
        legacy_origin: None,
        source_encoding: None,
        payload_encoding: None,
        object: encoded.digest.to_string(),
        object_bytes: usize::try_from(encoded.raw_bytes).unwrap_or(usize::MAX),
        // The plain index keeps no source copy (Q5). The flag keeps today's
        // record shape; readers decide source availability by extraction
        // method, as the mapping contract states.
        raw_source: true,
        chunks: artifact.chunks.len(),
        extracted_bytes: artifact.extracted_bytes(),
        facts: artifact.facts.len(),
        profile: Some(profile.clone()),
        older_extractor: false,
    }
}

/// One changed file of a plain publication.
pub struct PlainUpsert {
    pub input: CapturedInput,
    pub file: InventoryFile,
    pub captured: CapturedPayload,
}

pub enum PlainChange {
    Upsert(Box<PlainUpsert>),
    Delete(String),
}

impl PlainChange {
    pub fn path(&self) -> &str {
        match self {
            Self::Upsert(upsert) => &upsert.input.artifact.path,
            Self::Delete(path) => path,
        }
    }
}

/// A resource body (or its removal) under one of today's resource keys.
#[derive(Clone, Debug)]
pub struct PlainResource {
    pub key: String,
    pub body: Option<Vec<u8>>,
}

pub struct PlainPublication<'a> {
    /// Sorted by path, unique.
    pub changes: Vec<PlainChange>,
    pub resources: Vec<PlainResource>,
    /// Applied configuration published with this batch, if it changed.
    pub configuration: Option<&'a CollectionConfiguration>,
    /// Recount every file after this batch (a configuration change that
    /// replaced every file over several batches).
    pub recount: bool,
}

#[derive(Clone, Debug)]
pub struct PlainCommit {
    pub token: CurrentToken,
    pub files_changed: usize,
    pub chunks_added: u64,
    pub changed_artifacts: usize,
}

enum ReadSource {
    Snapshot(IndexReader),
    Stage(IndexStage),
}

/// A read of the plain index for the write side: a snapshot of one committed
/// publication, or a stage that also sees its own uncommitted batches.
pub struct PlainRead {
    source: ReadSource,
    scope: CurrentScope,
    state: Option<CollectionState>,
}

impl PlainRead {
    fn open(directory: &Path) -> Result<Self> {
        Self::from_source(ReadSource::Snapshot(IndexReader::open(directory)?))
    }
    fn from_source(source: ReadSource) -> Result<Self> {
        let reader = match &source {
            ReadSource::Snapshot(reader) => reader,
            ReadSource::Stage(stage) => stage.reader(),
        };
        let scope = super::plain::decode_stored_scope(
            &reader
                .meta(SCOPE_KEY)?
                .context("plain index has no scope; rebuild the index")?,
        )?;
        let state = super::plain::publication_state(reader)?;
        Ok(Self {
            source,
            scope,
            state,
        })
    }
    pub fn reader(&self) -> &IndexReader {
        match &self.source {
            ReadSource::Snapshot(reader) => reader,
            ReadSource::Stage(stage) => stage.reader(),
        }
    }
    /// The last completed full reconciliation stored with this publication.
    pub fn reconciliation(&self) -> Result<Option<Reconciliation>> {
        super::plain::stored_reconciliation(self.reader())
    }
    /// The same record, with the exclusions that its scan used.
    pub fn finished_scan(&self) -> Result<Option<super::plain::FinishedScan>> {
        let Some(check) = self.reconciliation()? else {
            return Ok(None);
        };
        // The record holds one digest over the roots and the exclusions of the
        // scan. The stored configuration names both, and is the scan's own only
        // if it gives that digest.
        let source_policy = self
            .collection_state()?
            .filter(|state| state.configuration.source_identity() == check.sources)
            .and_then(|state| state.configuration.source_policy_digest);
        Ok(Some(super::plain::FinishedScan {
            check,
            source_policy,
        }))
    }
    /// The stored file check record, file values and refusals.
    pub fn stored_files(&self) -> Result<StoredFiles> {
        super::file_checks::stored_files(self.reader())
    }
    /// Whether every stored file was produced by this build's extractor, so
    /// that a scan may reuse stored output for unchanged bytes.
    pub fn produced_here(&self) -> Result<bool> {
        super::file_checks::produced_here(self.reader())
    }
    pub fn scope(&self) -> &CurrentScope {
        &self.scope
    }
    /// The committed publication, also while a stage is open over it.
    pub fn sequence(&self) -> u64 {
        self.reader().sequence()
    }
    pub fn token(&self) -> CurrentToken {
        plain_token(&self.scope, self.sequence())
    }
    pub fn collection_state(&self) -> Result<Option<CollectionState>> {
        Ok(self.state.clone())
    }
    pub fn resource(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.reader().resource(key)
    }
    /// The compact captured input stored for one path.
    pub fn input(&self, path: &str) -> Result<Option<CapturedInput>> {
        self.reader()
            .file(path)?
            .map(|row| decode_record(&row.record))
            .transpose()
    }
    /// Whether this index still has content of `path` that a reader could get:
    /// its record and its stored extraction are readable and belong together. A
    /// path that is not indexed has none, and neither has one whose stored
    /// content is damaged. An error that says nothing about the content, such as
    /// a lock or a refused access, is returned.
    pub fn holds_content(&self, path: &str) -> Result<bool> {
        let read = || -> Result<bool> {
            let Some(row) = self.reader().file(path)? else {
                return Ok(false);
            };
            let CapturedInput { artifact, .. } = decode_record(&row.record)?;
            let retained = artifact.retained.as_ref().context("no extraction")?;
            let profile = retained.profile.as_ref().context("no profile")?;
            // The checks of `CurrentRead::stored_payload`, which refuses a read.
            ensure!(
                retained.legacy_origin.is_none()
                    && row.source_hash.to_string() == artifact.content_hash
                    && row.payload == retained.object.parse::<Sha256Digest>()?,
                "record of another content"
            );
            let raw = self.reader().payload(&row.payload)?;
            ensure!(
                raw.len() == retained.object_bytes,
                "content of other length"
            );
            super::plain::decode_retained_payload(&artifact, profile, &raw)?;
            Ok(true)
        };
        match read() {
            Err(error) if !leaves_content_unknown(&error) => Ok(false),
            known => known,
        }
    }
    pub fn inventory(&self, path: &str) -> Result<Option<InventoryFile>> {
        self.reader()
            .file(path)?
            .map(|row| Ok(serde_json::from_slice(&row.metadata)?))
            .transpose()
    }
    /// Every stored compact artifact, by path.
    pub fn artifacts(&self) -> Result<BTreeMap<String, Artifact>> {
        let mut artifacts = BTreeMap::new();
        self.visit_paths(&mut |path| {
            let input = self.input(path)?.context("listed index file missing")?;
            artifacts.insert(path.to_owned(), input.artifact);
            Ok(())
        })?;
        Ok(artifacts)
    }
    pub fn visit_paths(&self, visit: &mut dyn FnMut(&str) -> Result<()>) -> Result<()> {
        let mut after: Option<String> = None;
        loop {
            let page = self
                .reader()
                .lookup(&PathLookup::Files, "", after.as_deref(), 4096)?;
            for path in &page.paths {
                visit(path)?;
            }
            after = page.next_after;
            if after.is_none() {
                return Ok(());
            }
        }
    }
    /// The batch form of a stored file's extraction: the payload this index
    /// stores under the record's digest, else one a producer staged for this
    /// publication (`stage_payload`).
    pub fn captured(&self, compact: &Artifact) -> Result<CapturedPayload> {
        let digest: Sha256Digest = compact
            .retained
            .as_ref()
            .context("stored record has no extraction reference")?
            .object
            .parse()?;
        let raw = match self.reader().payload(&digest) {
            Ok(raw) => raw,
            Err(stored) => take_staged_payload(&digest)?.ok_or(stored)?,
        };
        CapturedPayload::from_stored(compact, raw)
    }
}

/// Whether a failed read of stored content says nothing about that content: the
/// database or the file system refused the access for a reason other than damage.
/// Every other failure is about bytes that were read.
pub(super) fn leaves_content_unknown(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<super::PrivateIntegrityFailure>()
        .is_none()
        && error.chain().any(|cause| {
            cause.is::<std::io::Error>()
                || cause
                    .downcast_ref::<rusqlite::Error>()
                    .is_some_and(|error| !index::is_index_damage(error))
        })
}

fn decode_record(bytes: &[u8]) -> Result<CapturedInput> {
    let input: CapturedInput = serde_json::from_slice(bytes)?;
    ensure!(
        input.bytes()? == bytes,
        "noncanonical plain index file record"
    );
    Ok(input)
}

impl FileStore {
    pub fn plain_index_present(&self) -> Result<bool> {
        Ok(self.directory().join(index::DATABASE_FILE).try_exists()?)
    }

    /// A collection directory whose index this build cannot read: the old
    /// current store and no plain index, or a plain index of another schema
    /// version or format.
    pub fn plain_old_format(&self) -> Result<bool> {
        Ok(
            self.directory().join("current.sqlite3").try_exists()?
                && !self.plain_index_present()?,
        )
    }

    /// A plain index of the previous schema version, positively recognized
    /// (Decision 186). Only an explicit rebuild discards it.
    pub fn plain_previous_version(&self) -> Result<bool> {
        let path = self.directory().join(index::DATABASE_FILE);
        if !path.try_exists()? {
            return Ok(false);
        }
        index::is_previous_version(&path)
    }

    /// Check the selected index format without opening its sources or a writer.
    pub fn check_index_format(&self, root: &str, collection: &str) -> Result<()> {
        ensure!(
            self.collection_id()? == collection,
            "foreign collection path"
        );
        if !self.plain_index_present()? {
            return Ok(());
        }
        let index = IndexReader::open(self.directory())?;
        let scope = super::plain::decode_stored_scope(
            &index.meta(SCOPE_KEY)?.context("index scope missing")?,
        )?;
        ensure!(
            scope.root == root && scope.collection == collection,
            "foreign current index scope"
        );
        Ok(())
    }

    pub fn plain_read(&self) -> Result<PlainRead> {
        PlainRead::open(self.directory())
    }

    /// The identity of the last commit, and nothing else of the index. A busy
    /// or recovering database is an error at once.
    pub fn plain_token_nowait(&self, root: &str, collection: &str) -> Result<CurrentToken> {
        let index = IndexReader::open_nowait(self.directory())?;
        let scope = super::plain::decode_stored_scope(
            &index
                .meta(SCOPE_KEY)?
                .context("plain index has no scope; rebuild the index")?,
        )?;
        ensure!(
            scope.root == root && scope.collection == collection,
            "foreign current index scope"
        );
        Ok(plain_token(&scope, index.sequence()))
    }

    /// Create the owner header (if absent) and an empty plain index for this
    /// scope and configuration. Refuses an existing index.
    pub fn plain_create(
        &self,
        writer: &WriterLock,
        scope: &CurrentScope,
        configuration: &CollectionConfiguration,
    ) -> Result<()> {
        super::gate::check_writer(self, writer)?;
        writer.invalidate_census_before_mutation()?;
        scope.validate()?;
        configuration.validate()?;
        ensure!(!self.plain_index_present()?, "plain index already exists");
        // Without a plain index an owner header names nothing; one left by an
        // interrupted creation for another scope is replaced.
        let owner = self.directory().join(super::database::OWNER_FILE);
        if owner.try_exists()?
            && super::database::owned_scope(self.directory()).ok().as_ref() != Some(scope)
        {
            std::fs::remove_file(&owner)?;
        }
        super::database::create_owner(
            self.directory(),
            scope,
            super::database::MAX_DATABASE_BYTES,
        )?;
        let state = CollectionState {
            version: 2,
            configuration: configuration.clone(),
            counts: Default::default(),
        };
        let mut index = IndexWriter::create(self.directory())?;
        index.apply(Batch {
            meta: vec![
                (SCOPE_KEY.into(), serde_json::to_vec(scope)?),
                (COLLECTION_STATE_KEY.into(), state.plain_bytes()?),
                (
                    LEXICAL_COMMIT_KEY.into(),
                    lexical_commit(scope, 0).as_bytes().to_vec(),
                ),
            ],
            ..Default::default()
        })?;
        Ok(())
    }

    pub fn plain_writer(&self, writer: &WriterLock) -> Result<PlainWriter> {
        super::gate::check_writer(self, writer)?;
        let read = self.plain_read()?;
        Ok(PlainWriter {
            index: IndexWriter::open(self.directory())?,
            scope: read.scope.clone(),
            directory: self.directory().to_path_buf(),
            reservation: None,
        })
    }

    /// Start a publication that stays invisible until its last batch. The
    /// caller keeps the collection writer lock until the stage is gone.
    pub fn plain_stage(&self, writer: &WriterLock) -> Result<PlainStage> {
        super::gate::check_writer(self, writer)?;
        Ok(PlainStage {
            read: PlainRead::from_source(ReadSource::Stage(IndexStage::begin(self.directory())?))?,
            directory: self.directory().to_path_buf(),
            pending_growth: 0,
            wal_before_batch: 0,
            reservation: None,
        })
    }
}

/// Several batches that become one publication. See `IndexStage` for what it
/// holds in memory and on disk.
pub struct PlainStage {
    read: PlainRead,
    directory: std::path::PathBuf,
    pending_growth: u64,
    wal_before_batch: u64,
    reservation: Option<Reservation>,
}

impl PlainStage {
    /// Reads that include every batch staged so far.
    pub fn read(&self) -> &PlainRead {
        &self.read
    }

    /// Stage one batch. The returned token names the publication that
    /// `commit` will make; no reader can select it before that. `observed`
    /// is written with it.
    pub fn publish(
        &mut self,
        publication: PlainPublication<'_>,
        scan: Option<ReconciledScan>,
        observed: &ObservedFiles,
    ) -> Result<PlainCommit> {
        self.stage_batch(publication, scan, observed, None)
    }

    /// Stage a batch against a fresh grant from the caller's collection.
    pub fn publish_reserved(
        &mut self,
        publication: PlainPublication<'_>,
        scan: Option<ReconciledScan>,
        observed: &ObservedFiles,
        reservation: &Reservation,
    ) -> Result<PlainCommit> {
        self.stage_batch(publication, scan, observed, Some(reservation))
    }

    fn stage_batch(
        &mut self,
        publication: PlainPublication<'_>,
        scan: Option<ReconciledScan>,
        observed: &ObservedFiles,
        reservation: Option<&Reservation>,
    ) -> Result<PlainCommit> {
        let prepared = prepare(&self.read, publication, scan, observed)?;
        let wal = wal_bytes(&self.directory);
        // Quota inventory already includes materialized WAL growth. Carry
        // forward the part of the previous estimate still absent from it.
        let pending = self
            .pending_growth
            .saturating_sub(wal.saturating_sub(self.wal_before_batch))
            .saturating_add(prepared.growth);
        check_space(&self.directory, prepared.growth, true)?;
        let reservation = admit_growth(&self.directory, &self.read.scope, pending, reservation)?;
        let ReadSource::Stage(stage) = &mut self.read.source else {
            anyhow::bail!("plain index stage has no open transaction");
        };
        let commit = stage.apply(&prepared.batch)?;
        self.read.state = prepared.state;
        self.pending_growth = pending;
        self.wal_before_batch = wal;
        self.reservation = Some(reservation);
        Ok(PlainCommit {
            token: plain_token(&self.read.scope, commit.sequence),
            files_changed: prepared.batch.files.len(),
            chunks_added: commit.chunks_added,
            changed_artifacts: prepared.changed_artifacts,
        })
    }

    /// The one visible step. Before it the previous publication and its
    /// reconciliation stay selected; after it the new ones are.
    pub fn commit(self) -> Result<CurrentToken> {
        let scope = self.read.scope;
        let ReadSource::Stage(stage) = self.read.source else {
            anyhow::bail!("plain index stage has no open transaction");
        };
        Ok(plain_token(&scope, stage.commit()?))
    }
}

/// The single writer of one collection's plain index. The caller holds the
/// collection writer lock for its lifetime.
pub struct PlainWriter {
    index: IndexWriter,
    scope: CurrentScope,
    directory: std::path::PathBuf,
    reservation: Option<Reservation>,
}

impl PlainWriter {
    /// Reuse the caller's publication grant, which must cover this collection.
    pub fn with_reservation(mut self, reservation: &Reservation) -> Self {
        self.reservation = Some(reservation.clone());
        self
    }

    pub fn scope(&self) -> &CurrentScope {
        &self.scope
    }

    /// Publish one batch in one transaction.
    pub fn publish(&mut self, publication: PlainPublication<'_>) -> Result<PlainCommit> {
        self.commit(
            publication,
            None,
            &ObservedFiles::default(),
            &mut |_| Ok(()),
        )
    }

    /// Publish the final batch of a scan, with what it observed of its files.
    /// For a complete scan, the record that it accounted for every saved file
    /// commits with it, bound to it.
    pub fn publish_final(
        &mut self,
        publication: PlainPublication<'_>,
        scan: Option<ReconciledScan>,
        observed: &ObservedFiles,
    ) -> Result<PlainCommit> {
        self.commit(publication, scan, observed, &mut |_| Ok(()))
    }

    /// Publish one batch while reporting bounded groups of removed files and
    /// reclaimed payloads inside the open transaction. Returning an error rolls
    /// back the transaction.
    pub fn publish_final_with_progress(
        &mut self,
        publication: PlainPublication<'_>,
        scan: Option<ReconciledScan>,
        observed: &ObservedFiles,
        on_progress: &mut dyn FnMut(BatchProgress) -> Result<()>,
    ) -> Result<PlainCommit> {
        self.commit(publication, scan, observed, on_progress)
    }

    /// Record a complete scan that found nothing to publish, with what it
    /// observed of its files, in one transaction. The publication and its
    /// token stay as they are, so continuations remain valid.
    pub fn record_reconciliation(
        &mut self,
        scan: ReconciledScan,
        observed: &ObservedFiles,
    ) -> Result<Reconciliation> {
        let read = PlainRead::open(&self.directory)?;
        ensure!(read.scope == self.scope, "plain index scope changed");
        let token = read.token();
        drop(read);
        let proof = scan.bind(revision(token));
        let mut meta = vec![(RECONCILIATION_KEY.to_owned(), proof.encode()?)];
        meta.extend(observed.meta()?);
        check_space(&self.directory, observed.growth()?, false)?;
        self.index.record(
            token.sequence,
            &index::Recorded {
                meta,
                stats: observed.stats.clone(),
                refusals: observed.refusals.clone(),
            },
        )?;
        Ok(proof)
    }

    fn commit(
        &mut self,
        publication: PlainPublication<'_>,
        scan: Option<ReconciledScan>,
        observed: &ObservedFiles,
        on_progress: &mut dyn FnMut(BatchProgress) -> Result<()>,
    ) -> Result<PlainCommit> {
        let _stage = airk_core::stage_timing::scope("publish.plain");
        let read = PlainRead::open(&self.directory)?;
        ensure!(read.scope == self.scope, "plain index scope changed");
        let prepared = prepare(&read, publication, scan, observed)?;
        let next = read.sequence() + 1;
        drop(read);
        check_space(&self.directory, prepared.growth, false)?;
        let _reservation = admit_growth(
            &self.directory,
            &self.scope,
            prepared.growth,
            self.reservation.as_ref(),
        )?;
        let files_changed = prepared.batch.files.len();
        let commit = self
            .index
            .apply_with_progress(prepared.batch, on_progress)?;
        ensure!(
            commit.sequence == next || (scan.is_none() && commit.sequence < next),
            "plain index sequence moved under the writer"
        );
        Ok(PlainCommit {
            token: plain_token(&self.scope, commit.sequence),
            files_changed,
            chunks_added: commit.chunks_added,
            changed_artifacts: prepared.changed_artifacts,
        })
    }
}

/// One publication's rows, worked out against the read it follows.
struct Prepared {
    batch: Batch,
    state: Option<CollectionState>,
    growth: u64,
    changed_artifacts: usize,
}

fn prepare(
    read: &PlainRead,
    publication: PlainPublication<'_>,
    scan: Option<ReconciledScan>,
    observed: &ObservedFiles,
) -> Result<Prepared> {
    ensure!(
        publication
            .changes
            .windows(2)
            .all(|pair| pair[0].path() < pair[1].path()),
        "plain publication paths are unsorted or repeated"
    );
    let mut plan =
        CollectionPlan::from_state(read.collection_state()?, publication.configuration, false)?;
    let mut files = Vec::with_capacity(publication.changes.len());
    let mut resources = Vec::new();
    let mut growth = 0u64;
    let mut changed_artifacts = 0usize;
    for change in publication.changes {
        let path = change.path().to_owned();
        let previous = read.input(&path)?;
        match change {
            PlainChange::Delete(path) => {
                plan.update(previous.as_ref().map(|input| &input.artifact), None)?;
                if previous.is_some() {
                    changed_artifacts += 1;
                }
                files.push(FileChange::Delete(path));
            }
            PlainChange::Upsert(upsert) => {
                plan.update(
                    previous.as_ref().map(|input| &input.artifact),
                    Some(&upsert.input.artifact),
                )?;
                changed_artifacts += 1;
                let entry = file_entry(*upsert)?;
                growth = growth
                    .saturating_add(entry.payload.stored_bytes() as u64)
                    .saturating_add(entry.record.len() as u64)
                    .saturating_add(entry.metadata.len() as u64)
                    .saturating_add(
                        entry
                            .chunks
                            .iter()
                            .map(|c| (c.citation.len() + c.terms.len()) as u64)
                            .sum::<u64>(),
                    );
                files.push(FileChange::Upsert(Box::new(entry)));
            }
        }
    }
    for resource in publication.resources {
        ensure!(
            resource.key != "embedding-cache",
            "plain publication resource key is reserved"
        );
        if !super::resources::KEYS.contains(&resource.key.as_str()) {
            super::source_examination::validate(&resource.key, resource.body.as_deref())?;
            ensure!(
                scan.is_some(),
                "only a complete reconciliation changes source examinations"
            );
        }
        growth = growth.saturating_add(resource.body.as_ref().map_or(0, Vec::len) as u64);
        resources.push(ResourceChange {
            key: resource.key,
            body: resource.body,
        });
    }
    let mut state = plan.into_state();
    if publication.recount
        && let Some(state) = state.as_mut()
    {
        // Every stored file after this batch: unchanged rows from the
        // snapshot, changed rows from the batch.
        let mut artifacts = read.artifacts()?;
        for change in &files {
            match change {
                FileChange::Delete(path) => {
                    artifacts.remove(path);
                }
                FileChange::Upsert(entry) => {
                    artifacts.insert(entry.path.clone(), decode_record(&entry.record)?.artifact);
                }
            }
        }
        state.recount(artifacts.values())?;
    }
    let next = read
        .sequence()
        .checked_add(1)
        .context("index sequence overflow")?;
    let mut meta = Vec::new();
    if let Some(state) = &state {
        meta.push((COLLECTION_STATE_KEY.to_owned(), state.plain_bytes()?));
    }
    let lexical = !files.is_empty();
    if lexical {
        meta.push((
            LEXICAL_COMMIT_KEY.to_owned(),
            lexical_commit(&read.scope, next).as_bytes().to_vec(),
        ));
    }
    if let Some(scan) = scan {
        let token = plain_token(&read.scope, next);
        meta.push((
            RECONCILIATION_KEY.to_owned(),
            scan.bind(revision(token)).encode()?,
        ));
    }
    for (key, value) in &meta {
        growth = growth.saturating_add((key.len() + value.len()) as u64);
    }
    meta.extend(observed.meta()?);
    growth = growth.saturating_add(observed.growth()?);
    Ok(Prepared {
        batch: Batch {
            files,
            stats: observed.stats.clone(),
            refusals: observed.refusals.clone(),
            resources,
            meta,
        },
        state,
        growth,
        changed_artifacts,
    })
}

/// Hold the logical admission for the write, reusing the caller's grant when supplied.
fn admit_growth(
    directory: &Path,
    scope: &CurrentScope,
    growth: u64,
    reservation: Option<&Reservation>,
) -> Result<Reservation> {
    let reservation = match reservation {
        Some(reservation) => {
            reservation.validate_collection_directory(directory)?;
            reservation.clone()
        }
        None => Quota::for_store(&FileStore::new(directory))?
            .reserve(&scope.collection, growth.max(1))?,
    };
    reservation.charge(growth)?;
    Ok(reservation)
}

fn index_file_bytes(directory: &Path, name: &str) -> u64 {
    std::fs::metadata(directory.join(name)).map_or(0, |metadata| metadata.len())
}

fn wal_bytes(directory: &Path) -> u64 {
    index_file_bytes(directory, &format!("{}-wal", index::DATABASE_FILE))
}

/// Free space on the volume and the index size cap (D8), before a batch.
fn check_space(directory: &Path, growth: u64, staged: bool) -> Result<()> {
    let wal = wal_bytes(directory);
    let stored = index_file_bytes(directory, index::DATABASE_FILE).saturating_add(wal);
    if stored.saturating_add(growth) > MAX_INDEX_BYTES {
        return Err(anyhow::Error::new(IndexSizeCap {
            index_bytes: stored,
            cap_bytes: MAX_INDEX_BYTES,
        }));
    }
    // A batch may briefly need its growth twice (database and WAL). What a
    // stage already wrote to the WAL still has to reach the database.
    let owed = if staged { wal } else { 0 };
    crate::capacity::probe(directory)?.require_growth(growth.saturating_mul(2).saturating_add(owed))
}

pub(crate) struct CurrentFtsPermit {
    directory: std::path::PathBuf,
    scope: CurrentScope,
    token: CurrentToken,
    settings: Sha256Digest,
    collection_state: Vec<u8>,
    lexical_commit: Sha256Digest,
}

impl FileStore {
    pub(crate) fn capture_current_fts_permit(
        &self,
        writer: &WriterLock,
    ) -> Result<CurrentFtsPermit> {
        let directory = super::gate::check_writer(self, writer)?;
        let snapshot = IndexWriter::fts_publication_snapshot(&directory)?;
        let scope = super::plain::decode_stored_scope(&snapshot.scope)?;
        ensure!(
            scope.collection == self.collection_id()?,
            "foreign Current repair scope"
        );
        CollectionState::decode_plain(&snapshot.collection_state)?;
        let token = plain_token(&scope, snapshot.sequence);
        let settings =
            crate::service::collection::settings_digest_with_writer(self, &scope.root, writer)?;
        Ok(CurrentFtsPermit {
            directory,
            scope,
            token,
            settings,
            collection_state: snapshot.collection_state,
            lexical_commit: snapshot.lexical_commit,
        })
    }

    pub(crate) fn restore_current_fts(
        &self,
        writer: &WriterLock,
        permit: &CurrentFtsPermit,
        proposal: &index::FtsRestore<'_>,
        checkpoint: impl Fn() -> Result<()>,
    ) -> Result<CurrentToken> {
        let directory = super::gate::check_writer(self, writer)?;
        ensure!(
            directory == permit.directory
                && permit.token == plain_token(&permit.scope, proposal.sequence),
            "stale or foreign Current FTS repair permit"
        );
        checkpoint()?;
        ensure!(
            crate::service::collection::settings_digest_with_writer(
                self,
                &permit.scope.root,
                writer,
            )? == permit.settings,
            "Current FTS repair saved settings changed"
        );
        check_space(&directory, 4 * index::FTS_RESTORE_MAX_BYTES as u64, false)?;
        writer.invalidate_census_before_mutation()?;
        let next = IndexWriter::restore_fts(
            &directory,
            proposal,
            index::FtsPublication::Current {
                scope: &permit.scope,
                collection_state: &permit.collection_state,
                lexical_commit: permit.lexical_commit,
            },
            checkpoint,
            |record, retained| repair_chunk_terms(proposal, record, retained),
        )?;
        Ok(plain_token(&permit.scope, next))
    }
}

#[cfg(test)]
impl PlainWriter {
    pub(super) fn restore_missing_fts_row(
        &self,
        store: &FileStore,
        writer: &WriterLock,
        permit: &CurrentFtsPermit,
        proposal: &index::FtsRestore<'_>,
        checkpoint: impl Fn() -> Result<()>,
    ) -> Result<CurrentToken> {
        ensure!(
            self.directory.canonicalize()? == permit.directory && self.scope == permit.scope,
            "stale or foreign Current FTS repair permit"
        );
        store.restore_current_fts(writer, permit, proposal, checkpoint)
    }
}

fn repair_chunk_terms(
    proposal: &index::FtsRestore<'_>,
    record: &[u8],
    retained: &[u8],
) -> Result<String> {
    use sha2::{Digest, Sha256};

    let compact = decode_record(record)?.artifact;
    let reference = compact
        .retained
        .as_ref()
        .context("Current FTS repair has no retained reference")?;
    let profile = reference
        .profile
        .as_ref()
        .context("Current FTS repair has no extraction profile")?;
    ensure!(
        compact.path == proposal.missing.path
            && compact.extraction_method == "utf8"
            && compact.content_hash.parse::<Sha256Digest>()? == proposal.source_hash
            && reference.legacy_origin.is_none()
            && reference.object.parse::<Sha256Digest>()? == proposal.payload_digest
            && reference.object_bytes == retained.len(),
        "Current FTS repair retained binding differs"
    );
    let (artifact, payload) = super::plain::decode_retained_payload(&compact, profile, retained)?;
    ensure!(
        payload.text.len() == compact.bytes
            && Sha256Digest::from_bytes(Sha256::digest(payload.text.as_bytes()).into())
                == proposal.source_hash,
        "Current FTS repair original source differs"
    );
    let (ordinal, stable_id, citation) = proposal
        .missing
        .expected
        .context("Current FTS repair expected chunk is absent")?;
    let chunk = artifact
        .chunks
        .get(usize::try_from(ordinal)?)
        .context("Current FTS repair retained chunk ordinal is absent")?;
    let rebuilt = plain_chunk(&compact, u64::from(ordinal), chunk)?;
    ensure!(
        rebuilt.stable_id == stable_id && rebuilt.citation.as_slice() == citation,
        "Current FTS repair retained citation differs"
    );
    Ok(rebuilt.terms)
}

/// The engine entry of one changed file, per the mapping contract.
fn file_entry(upsert: PlainUpsert) -> Result<FileEntry> {
    let PlainUpsert {
        input,
        file,
        captured,
    } = upsert;
    let compact = &input.artifact;
    let path = &compact.path;
    let full = &captured.artifact;
    ensure!(
        full.path == *path
            && full.content_hash == compact.content_hash
            && compact.retained.as_ref().map(|r| r.object.as_str())
                == Some(captured.encoded.digest.to_string().as_str()),
        "captured extraction differs from its file record"
    );
    let mut chunks = Vec::with_capacity(full.chunks.len());
    for (ordinal, chunk) in full.chunks.iter().enumerate() {
        chunks.push(plain_chunk(compact, ordinal as u64, chunk)?);
    }
    let mut handles = vec![Handle {
        kind: HandleKind::Artifact,
        value: file.state.artifact_id.as_bytes().to_vec(),
    }];
    let mut units = std::collections::BTreeSet::new();
    for record in &file.continuity {
        let value = serde_json::to_vec(&record.key)?;
        if units.insert(value.clone()) {
            handles.push(Handle {
                kind: HandleKind::Unit,
                value,
            });
        }
    }
    Ok(FileEntry {
        path: path.clone(),
        source_hash: compact.content_hash.parse()?,
        language: compact.language.clone(),
        record: input.bytes()?,
        metadata: serde_json::to_vec(&file)?,
        stat: None,
        selectors: postings::plain_selectors(full, input.postings_version)?,
        payload: captured.encoded,
        chunks,
        handles,
    })
}

pub(super) fn plain_chunk(
    compact: &Artifact,
    ordinal: u64,
    chunk: &airk_core::Chunk,
) -> Result<ChunkEntry> {
    let path = &compact.path;
    let citation = Citation {
        path: path.clone(),
        content_hash: compact.content_hash.clone(),
        start_line: chunk.start_line,
        end_line: chunk.end_line,
        location: chunk.location.clone(),
    };
    let terms = lexical::chunk_terms(path, &chunk.text);
    Ok(ChunkEntry {
        stable_id: lexical::stable_id(path, ordinal)?,
        citation: serde_json::to_string(&citation)?.into_bytes(),
        terms,
    })
}

// SPDX-License-Identifier: Apache-2.0
//! Plain index store: ordinary SQLite tables and FTS5.
//!
//! Atomicity is the SQLite transaction. Nothing here proves stored bytes
//! against tampering; see CONTRACT.md. The engine stores prepared, neutral
//! records and returns them unchanged: it does not interpret the caller's
//! compact file record, metadata, citations or payloads.
mod reader;
mod schema;
pub(crate) use schema::{is_previous_version, previous_version_meta};
#[cfg(test)]
mod tests;
mod writer;

pub use reader::{
    FileRow, IndexReader, LexicalAfter, LexicalHit, LexicalOrder, LexicalQuery, MAX_LEXICAL_HITS,
    MAX_PAGE, PathLookup, PathPage,
};
pub use schema::IncompatibleIndex;
#[cfg(test)]
pub(crate) use schema::classify_index_sqlite_error;
pub(crate) use schema::{
    is_future_version, is_index_damage, is_legacy_database, is_older_plain_version,
};
#[cfg(any(test, feature = "test-support"))]
pub use writer::set_verify_snapshot_sql_hook;
pub use writer::{Batch, BatchProgress, Commit, IndexStage, IndexWriter, Recorded};
pub(crate) use writer::{FTS_RESTORE_MAX_BYTES, FtsPublication, FtsRestore, FtsWitness};

use airk_core::identity::Sha256Digest;
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};

pub const DATABASE_FILE: &str = "index.sqlite3";
pub const FORMAT: &str = "airk-index/2";
pub const MAX_PATH_BYTES: usize = 8192;
/// One stored payload as the caller's raw bytes; larger extractions are refused.
pub const MAX_PAYLOAD_BYTES: usize = 64 << 20;
pub const MAX_RECORD_BYTES: usize = 262_144;
pub const MAX_METADATA_BYTES: usize = 16 << 20;
pub const MAX_RESOURCE_BYTES: usize = 64 << 20;

/// A lookup key that names files, apart from the path and language columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SelectorKind {
    FactName = 1,
    FactKind = 2,
    EdgeSource = 3,
    EdgeTarget = 4,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Selector {
    pub kind: SelectorKind,
    pub value: String,
}

/// A stable identity that resolves to the file currently holding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum HandleKind {
    Artifact = 1,
    Unit = 2,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Handle {
    pub kind: HandleKind,
    pub value: Vec<u8>,
}

/// What a scan observed of a source file without its content: the values an
/// automatic check compares before it opens the file again, and the ignore
/// rules that admitted it. A scan stores them only when the file did not
/// change while it was read and its last change is older than the margin;
/// otherwise it stores none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileStat {
    pub size: u64,
    /// Nanoseconds since the Unix epoch.
    pub modified_ns: i64,
    /// The native change time, in nanoseconds since the Unix epoch.
    pub changed_ns: i64,
    /// The native volume and file identity, at most [`MAX_FILE_ID_BYTES`].
    pub file_id: Vec<u8>,
    /// The caller's digest of every ignore control that applied to the file.
    pub rules: Sha256Digest,
}

pub const MAX_FILE_ID_BYTES: usize = 64;
/// Files that indexing refused and whose refusal a scan remembers.
pub const MAX_REFUSALS: usize = 1_000_000;
pub const MAX_REFUSAL_CAUSE_BYTES: usize = 32;
pub const MAX_REFUSAL_REASON_BYTES: usize = 1024;
/// Bytes that one stored integer column is charged, in growth estimates.
const INTEGER_BYTES: u64 = 8;

/// A file that indexing refused for its content, format or an extraction
/// limit, remembered with the values it had, so that an automatic check does
/// not open it again while they stay the same. It has no `files` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The caller's short cause, such as `format`.
    pub cause: String,
    /// The caller's reason, as reported.
    pub reason: String,
    pub stat: FileStat,
}

impl FileStat {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            !self.file_id.is_empty()
                && self.file_id.len() <= MAX_FILE_ID_BYTES
                && i64::try_from(self.size).is_ok(),
            "invalid file values"
        );
        Ok(())
    }

    /// The bytes that storing these values may add, for the size and
    /// free-space checks.
    pub fn stored_bytes(&self) -> u64 {
        3 * INTEGER_BYTES + self.file_id.len() as u64 + 32
    }
}

impl Refusal {
    pub(crate) fn validate(&self) -> Result<()> {
        self.stat.validate()?;
        ensure!(
            !self.cause.is_empty()
                && self.cause.len() <= MAX_REFUSAL_CAUSE_BYTES
                && self.reason.len() <= MAX_REFUSAL_REASON_BYTES,
            "invalid file refusal"
        );
        Ok(())
    }

    /// The bytes that storing this refusal under `path` may add.
    pub fn stored_bytes(&self, path: &str) -> u64 {
        (path.len() + self.cause.len() + self.reason.len()) as u64 + self.stat.stored_bytes()
    }
}

/// One file's extraction, compressed by the caller's worker before the
/// single writer stores it. The digest names the raw bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedPayload {
    pub digest: Sha256Digest,
    pub raw_bytes: u64,
    pub(crate) encoding: u8,
    pub(crate) body: Vec<u8>,
}

const ENCODING_RAW: u8 = 0;
const ENCODING_LZ4: u8 = 1;

impl EncodedPayload {
    pub fn encode(raw: &[u8]) -> Result<Self> {
        ensure!(
            raw.len() <= MAX_PAYLOAD_BYTES,
            "index payload exceeds byte limit"
        );
        let digest = Sha256Digest::from_bytes(Sha256::digest(raw).into());
        let compressed = lz4_flex::block::compress(raw);
        let (encoding, body) = if compressed.len() < raw.len() {
            (ENCODING_LZ4, compressed)
        } else {
            (ENCODING_RAW, raw.to_vec())
        };
        Ok(Self {
            digest,
            raw_bytes: raw.len() as u64,
            encoding,
            body,
        })
    }

    pub fn stored_bytes(&self) -> usize {
        self.body.len()
    }
}

pub(crate) fn decode_payload(encoding: u8, raw_bytes: u64, body: &[u8]) -> Result<Vec<u8>> {
    let length = usize::try_from(raw_bytes)?;
    ensure!(
        length <= MAX_PAYLOAD_BYTES,
        "index payload exceeds byte limit"
    );
    let raw = match encoding {
        ENCODING_RAW => body.to_vec(),
        ENCODING_LZ4 => lz4_flex::block::decompress(body, length)?,
        _ => anyhow::bail!("unsupported index payload encoding"),
    };
    ensure!(raw.len() == length, "index payload length differs");
    Ok(raw)
}

/// One citation unit of a file with its prepared lexical terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkEntry {
    pub stable_id: Sha256Digest,
    /// The caller's citation, returned unchanged with a lexical hit.
    pub citation: Vec<u8>,
    /// Space-separated terms, already normalized and prefixed by the caller.
    pub terms: String,
}

/// Everything the writer stores for one file.
#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: String,
    pub source_hash: Sha256Digest,
    pub language: String,
    /// The caller's compact file record, returned unchanged.
    pub record: Vec<u8>,
    /// The caller's file metadata, returned unchanged.
    pub metadata: Vec<u8>,
    pub stat: Option<FileStat>,
    pub payload: EncodedPayload,
    pub chunks: Vec<ChunkEntry>,
    pub selectors: Vec<Selector>,
    pub handles: Vec<Handle>,
}

#[derive(Clone, Debug)]
pub enum FileChange {
    Upsert(Box<FileEntry>),
    Delete(String),
}

impl FileChange {
    pub fn path(&self) -> &str {
        match self {
            Self::Upsert(entry) => &entry.path,
            Self::Delete(path) => path,
        }
    }
}

/// A named value outside the file tables. `None` removes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceChange {
    pub key: String,
    pub body: Option<Vec<u8>>,
}

/// Whether a collection-directory entry is a current or predecessor index file: the
/// database, its SQLite sidecars or a vector generation file.
pub fn is_index_file(name: &str) -> bool {
    name.strip_prefix(DATABASE_FILE)
        .is_some_and(|suffix| matches!(suffix, "" | "-wal" | "-shm" | "-journal"))
        || name
            .strip_prefix("vectors-")
            .and_then(|name| name.strip_suffix(".f32"))
            .is_some_and(|generation| generation.parse::<u64>().is_ok())
}

pub fn validate_path(path: &str) -> Result<()> {
    ensure!(
        !path.is_empty()
            && path.len() <= MAX_PATH_BYTES
            && !path.contains('\0')
            && !path.contains('\\'),
        "invalid index path"
    );
    Ok(())
}

/// The lexical `MATCH` expression for terms that must all be present.
pub(crate) fn match_all(terms: &[String]) -> Result<String> {
    use airk_core::lexical::MAX_QUERY_TERMS;
    ensure!(
        !terms.is_empty() && terms.len() <= MAX_QUERY_TERMS,
        "lexical query needs between 1 and {MAX_QUERY_TERMS} terms"
    );
    Ok(terms
        .iter()
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND "))
}

/// Typed error raised directly at an index file reader when one of an index's
/// own files (`active.json` syntax/truncation, `index.sqlite3` corruption/
/// truncation/missing required metadata, or an interrupted FTS5 rebuild marker)
/// proves damage.
///
/// Never raised for service registry errors, adoption receipts, install
/// pointers, locks, permissions, `SQLITE_SCHEMA`, symlinks, foreign ownership,
/// valid-JSON unknown manifest schemas, or incompatible/future index versions.
#[derive(Debug)]
pub struct CorruptIndex(pub String);

impl std::fmt::Display for CorruptIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CorruptIndex {}

impl CorruptIndex {
    /// Mark `cause` as proof of damage. The cause stays below the mark, because
    /// failure codes and the private failure detail are taken from it.
    pub(crate) fn proved_by(what: &str, cause: impl Into<anyhow::Error>) -> anyhow::Error {
        cause.into().context(Self(what.into()))
    }
}

/// Whether `error` carries a typed [`CorruptIndex`] proved while reading one
/// of an index's own files, as its own error or as the mark of a cause.
pub fn is_corrupt_index_error(error: &anyhow::Error) -> bool {
    error.is::<CorruptIndex>() || error.chain().any(|cause| cause.is::<CorruptIndex>())
}

// SPDX-License-Identifier: Apache-2.0
//! A reader is one SQLite read transaction: a stable snapshot of one
//! publication, unaffected by later commits until it is dropped.
use super::{
    DATABASE_FILE, FileStat, Handle, MAX_REFUSALS, Refusal, Selector, decode_payload, match_all,
    schema, validate_path,
};
use airk_core::identity::{ArtifactId, Sha256Digest};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

pub const MAX_PAGE: usize = 4096;
pub const MAX_LEXICAL_HITS: usize = 10_000;
/// Virtual machine steps between two looks at the caller's deadline.
const PROGRESS_OPERATIONS: std::ffi::c_int = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FtsMissIdentity {
    pub(crate) artifact: ArtifactId,
    pub(crate) source_hash: Sha256Digest,
    pub(crate) payload_digest: Sha256Digest,
    pub(crate) ordinal: u32,
    pub(crate) stable_id: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    pub source_hash: Sha256Digest,
    pub language: String,
    pub record: Vec<u8>,
    pub metadata: Vec<u8>,
    pub payload: Sha256Digest,
    pub stat: Option<FileStat>,
    pub changed_sequence: u64,
}

/// One bounded stored chunk identity and its exact physical FTS row state.
pub(crate) struct FtsRepairRow {
    pub(crate) ordinal: u32,
    pub(crate) stable_id: Sha256Digest,
    pub(crate) citation: Vec<u8>,
    pub(crate) present: bool,
}

/// Which files a path lookup lists.
#[derive(Clone, Debug)]
pub enum PathLookup {
    Files,
    Language(String),
    Selector(Selector),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathPage {
    pub paths: Vec<String>,
    /// The last path returned, when more may follow.
    pub next_after: Option<String>,
}

#[derive(Clone, Debug)]
pub struct LexicalQuery {
    /// Terms in the stored form; every one must occur in a hit.
    pub terms: Vec<String>,
    pub path_prefix: Option<String>,
    /// Only these paths, when given.
    pub paths: Option<Vec<String>>,
    pub limit: usize,
    /// BM25 order when true; stable-identity order when false.
    pub ranked: bool,
}

/// The order of an unranked keyset lexical page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LexicalOrder {
    StableId,
    /// Path byte order, then chunk ordinal.
    Path,
}

/// The exclusive (or, when `inclusive`, inclusive) continuation of a keyset page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LexicalAfter {
    StableId {
        id: Sha256Digest,
        inclusive: bool,
    },
    Path {
        path: String,
        ordinal: u32,
        inclusive: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct LexicalHit {
    pub path: String,
    pub ordinal: u32,
    pub stable_id: Sha256Digest,
    pub citation: Vec<u8>,
    /// SQLite's BM25 value: lower is a better match. Zero when unranked.
    pub rank: f64,
}

pub struct IndexReader {
    pub(super) connection: Connection,
    sequence: u64,
}

fn digest(bytes: Vec<u8>) -> Result<Sha256Digest> {
    Ok(Sha256Digest::from_bytes(bytes.try_into().map_err(
        |_| anyhow::anyhow!("stored digest has the wrong length"),
    )?))
}

/// FTS5 stores one variable-length integer per column, and `fts` has one.
fn unit_length(size: &[u8]) -> Result<u64> {
    let mut value = 0u64;
    for (position, byte) in size.iter().take(9).enumerate() {
        if position == 8 {
            return Ok((value << 8) | u64::from(*byte));
        }
        value = (value << 7) | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    anyhow::bail!("the lexical index holds no length for a unit")
}

fn after_key(after: Option<&str>) -> &str {
    after.unwrap_or("")
}

impl IndexReader {
    pub fn open(directory: &Path) -> Result<Self> {
        let connection = schema::open_reader(&directory.join(DATABASE_FILE))?;
        Self::snapshot(connection)
    }

    pub(crate) fn open_nowait(directory: &Path) -> Result<Self> {
        let connection = schema::open_reader_nowait(&directory.join(DATABASE_FILE))?;
        Self::snapshot(connection)
    }

    fn snapshot(connection: Connection) -> Result<Self> {
        // The first read inside BEGIN fixes the snapshot for this reader.
        connection
            .execute_batch("BEGIN DEFERRED")
            .map_err(schema::classify_index_sqlite_error)?;
        Self::within(connection)
    }

    /// Read through a connection that already has a transaction open. A writer
    /// reads its own uncommitted rows this way; `sequence` stays the committed
    /// publication it started from.
    pub(super) fn within(connection: Connection) -> Result<Self> {
        let sequence = u64::try_from(schema::meta_integer(&connection, "sequence")?.ok_or_else(
            || anyhow::Error::new(super::CorruptIndex("index sequence missing".into())),
        )?)?;
        Ok(Self {
            connection,
            sequence,
        })
    }

    pub(super) fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn resource(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .query_row("SELECT body FROM resources WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Every resource below one `/`-terminated key prefix, in key order. More
    /// than `limit` rows is an error, never a shortened answer.
    pub(crate) fn resources_below(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<(String, Vec<u8>)>> {
        let family = prefix
            .strip_suffix('/')
            .context("resource prefix must end with a separator")?;
        // `0` directly follows `/` in key order.
        let rows = self
            .connection
            .prepare_cached(
                "SELECT key,body FROM resources WHERE key>=?1 AND key<?2 ORDER BY key LIMIT ?3",
            )?
            .query_map(
                params![prefix, format!("{family}0"), i64::try_from(limit)? + 1],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(rows.len() <= limit, "too many index resources below a key");
        Ok(rows)
    }

    pub fn file(&self, path: &str) -> Result<Option<FileRow>> {
        validate_path(path)?;
        self.connection
            .query_row(
                "SELECT path,source_hash,language,record,metadata,payload,stat_size,stat_modified_ns,stat_changed_ns,stat_file_id,stat_rules,changed_sequence FROM files WHERE path=?1",
                [path],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                        row.get::<_, Vec<u8>>(4)?,
                        row.get::<_, Vec<u8>>(5)?,
                        [
                            row.get::<_, Option<i64>>(6)?,
                            row.get::<_, Option<i64>>(7)?,
                            row.get::<_, Option<i64>>(8)?,
                        ],
                        [
                            row.get::<_, Option<Vec<u8>>>(9)?,
                            row.get::<_, Option<Vec<u8>>>(10)?,
                        ],
                        row.get::<_, i64>(11)?,
                    ))
                },
            )
            .optional()?
            .map(|(path, hash, language, record, metadata, payload, times, ids, changed)| {
                Ok(FileRow {
                    path,
                    source_hash: digest(hash)?,
                    language,
                    record,
                    metadata,
                    payload: digest(payload)?,
                    stat: file_stat(times, ids)?,
                    changed_sequence: u64::try_from(changed)?,
                })
            })
            .transpose()
    }

    /// Whether the indexed file at `path` has a stored file-check stamp.
    pub fn has_file_stat(&self, path: &str) -> Result<bool> {
        validate_path(path)?;
        Ok(self
            .connection
            .query_row(
                "SELECT stat_size IS NOT NULL AND stat_modified_ns IS NOT NULL \
                 AND stat_changed_ns IS NOT NULL AND stat_file_id IS NOT NULL \
                 AND stat_rules IS NOT NULL FROM files WHERE path=?1",
                [path],
                |row| row.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    /// Every stored file's values, by path. A file without complete values is
    /// left out.
    pub fn file_stats(&self) -> Result<std::collections::BTreeMap<String, FileStat>> {
        let mut statement = self.connection.prepare(
            "SELECT path,stat_size,stat_modified_ns,stat_changed_ns,stat_file_id,stat_rules FROM files
             WHERE stat_size IS NOT NULL AND stat_modified_ns IS NOT NULL
               AND stat_changed_ns IS NOT NULL AND stat_file_id IS NOT NULL
               AND stat_rules IS NOT NULL",
        )?;
        let mut rows = statement.query([])?;
        let mut stats = std::collections::BTreeMap::new();
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            let stat = file_stat(
                [row.get(1)?, row.get(2)?, row.get(3)?],
                [row.get(4)?, row.get(5)?],
            )?
            .context("stored file values are incomplete")?;
            stats.insert(path, stat);
        }
        Ok(stats)
    }

    /// Every remembered refusal, by path.
    pub fn refusals(&self) -> Result<std::collections::BTreeMap<String, Refusal>> {
        let mut statement = self.connection.prepare(
            "SELECT path,cause,reason,stat_size,stat_modified_ns,stat_changed_ns,stat_file_id,stat_rules
             FROM refusals ORDER BY path LIMIT ?1",
        )?;
        let mut rows = statement.query([i64::try_from(MAX_REFUSALS)? + 1])?;
        let mut refusals = std::collections::BTreeMap::new();
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            let refusal = Refusal {
                cause: row.get(1)?,
                reason: row.get(2)?,
                stat: file_stat(
                    [row.get(3)?, row.get(4)?, row.get(5)?],
                    [row.get(6)?, row.get(7)?],
                )?
                .context("stored refusal values are incomplete")?,
            };
            refusal.validate()?;
            refusals.insert(path, refusal);
        }
        ensure!(
            refusals.len() <= MAX_REFUSALS,
            "too many remembered refusals"
        );
        Ok(refusals)
    }

    /// Use an indexed two-row lookahead. Reject even an unauthorized sibling
    /// instead of scanning hidden paths to prove the selected file is unique.
    pub(crate) fn exact_fts_miss_identity(
        &self,
        path: &str,
        maximum_chunks: usize,
    ) -> Result<Option<FtsMissIdentity>> {
        validate_path(path)?;
        let prefix_count: i64 = self.connection.query_row(
            "SELECT count(*) FROM (
                SELECT path FROM files WHERE path>=?1 ORDER BY path LIMIT 2
             ) WHERE substr(path,1,length(?1))=?1",
            [path],
            |row| row.get(0),
        )?;
        if prefix_count != 1 {
            return Ok(None);
        }
        let maximum_bytes = i64::try_from(super::FTS_RESTORE_MAX_BYTES)?;
        let mut handle = self.connection.prepare_cached(
            "SELECT h.value, f.source_hash, f.payload
             FROM files f JOIN handles h ON h.file_id=f.id JOIN payloads p ON f.payload=p.digest
             WHERE f.path=?1 AND h.kind=?2 AND typeof(h.value)='blob' AND length(h.value)=16
               AND typeof(f.source_hash)='blob' AND length(f.source_hash)=32
               AND typeof(f.payload)='blob' AND length(f.payload)=32 AND length(f.record)<=?3
               AND p.raw_bytes BETWEEN 0 AND ?3 AND length(p.body)<=?3
             LIMIT 2",
        )?;
        let mut handles = handle.query(params![
            path,
            super::HandleKind::Artifact as u8,
            maximum_bytes
        ])?;
        let Some(row) = handles.next()? else {
            return Ok(None);
        };
        let artifact: Vec<u8> = row.get(0)?;
        let artifact = ArtifactId::from_bytes(
            artifact
                .try_into()
                .map_err(|_| anyhow::anyhow!("stored artifact handle has the wrong length"))?,
        );
        let source_hash = digest(row.get(1)?)?;
        let payload_digest = digest(row.get(2)?)?;
        if handles.next()?.is_some() {
            return Ok(None);
        }

        let mut chunks = self.connection.prepare_cached(
            "SELECT c.ordinal, CASE WHEN length(c.stable_id)=32 THEN c.stable_id END,
                    EXISTS (SELECT 1 FROM fts WHERE fts.rowid=c.id)
             FROM chunks c JOIN files f ON c.file_id=f.id
             WHERE f.path=?1 ORDER BY c.ordinal LIMIT ?2",
        )?;
        let mut rows = chunks.query(params![
            path,
            i64::try_from(maximum_chunks.saturating_add(1))?
        ])?;
        let mut missing = None;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            if count == maximum_chunks {
                return Ok(None);
            }
            count += 1;
            if !row.get::<_, bool>(2)? {
                let Some(stable_id): Option<Vec<u8>> = row.get(1)? else {
                    return Ok(None);
                };
                if missing.replace((row.get(0)?, digest(stable_id)?)).is_some() {
                    return Ok(None);
                }
            }
        }
        Ok(missing.map(|(ordinal, stable_id)| FtsMissIdentity {
            artifact,
            source_hash,
            payload_digest,
            ordinal,
            stable_id,
        }))
    }

    /// Return the entire bounded chunk roster or decline the file before
    /// loading its retained record or payload.
    pub(crate) fn fts_repair_rows(
        &self,
        path: &str,
        maximum_chunks: usize,
    ) -> Result<Option<Vec<FtsRepairRow>>> {
        validate_path(path)?;
        let maximum_bytes = i64::try_from(super::FTS_RESTORE_MAX_BYTES)?;
        let eligible: bool = self.connection.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM files f JOIN payloads p ON f.payload=p.digest
                WHERE f.path=?1 AND length(f.record)<=?2
                    AND p.raw_bytes BETWEEN 0 AND ?2 AND length(p.body)<=?2
            )",
            params![path, maximum_bytes],
            |row| row.get(0),
        )?;
        if !eligible {
            return Ok(None);
        }
        let mut statement = self.connection.prepare_cached(
            "SELECT c.ordinal,c.stable_id,
                    CASE WHEN length(c.citation)<=?2 THEN c.citation END,
                    EXISTS (SELECT 1 FROM fts WHERE fts.rowid=c.id)
             FROM chunks c JOIN files f ON c.file_id=f.id
             WHERE f.path=?1 ORDER BY c.ordinal LIMIT ?3",
        )?;
        let mut cursor = statement.query(params![
            path,
            maximum_bytes,
            i64::try_from(maximum_chunks.saturating_add(1))?
        ])?;
        let mut chunks = Vec::new();
        let mut citation_bytes = 0usize;
        while let Some(row) = cursor.next()? {
            let Some(citation): Option<Vec<u8>> = row.get(2)? else {
                return Ok(None);
            };
            citation_bytes = citation_bytes.saturating_add(citation.len());
            if chunks.len() == maximum_chunks || citation_bytes > super::FTS_RESTORE_MAX_BYTES {
                return Ok(None);
            }
            chunks.push(FtsRepairRow {
                ordinal: row.get(0)?,
                stable_id: digest(row.get(1)?)?,
                citation,
                present: row.get(3)?,
            });
        }
        Ok((!chunks.is_empty()).then_some(chunks))
    }

    /// The raw bytes of a stored payload, checked against their digest.
    pub fn payload(&self, digest: &Sha256Digest) -> Result<Vec<u8>> {
        let (raw_bytes, encoding, body): (i64, u8, Vec<u8>) = self
            .connection
            .query_row(
                "SELECT raw_bytes,encoding,body FROM payloads WHERE digest=?1",
                [digest.as_bytes().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or(crate::current::PrivateIntegrityFailure)
            .context("index payload row is missing")?;
        let raw = decode_payload(encoding, u64::try_from(raw_bytes)?, &body)
            .context(crate::current::PrivateIntegrityFailure)?;
        use sha2::{Digest, Sha256};
        if Sha256::digest(&raw).as_slice() != digest.as_bytes() {
            return Err(crate::current::PrivateIntegrityFailure)
                .context("index payload does not match its digest; rebuild the index");
        }
        Ok(raw)
    }

    pub fn file_count(&self) -> Result<u64> {
        Ok(u64::try_from(self.connection.query_row(
            "SELECT count(*) FROM files",
            [],
            |row| row.get::<_, i64>(0),
        )?)?)
    }

    /// Paths in byte order after `after`, under `prefix`.
    pub fn lookup(
        &self,
        lookup: &PathLookup,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<PathPage> {
        ensure!(
            (1..=MAX_PAGE).contains(&limit),
            "path page limit out of range"
        );
        // A page starting at the prefix itself must include a path equal to it.
        let include_prefix = !prefix.is_empty() && after.is_none_or(|after| after < prefix);
        let after = after_key(after).max(prefix);
        let fetch = i64::try_from(limit + 1)?;
        let mut paths = match lookup {
            PathLookup::Files => self.collect_paths(
                "SELECT path FROM files WHERE path>?1 AND substr(path,1,length(?2))=?2 ORDER BY path LIMIT ?3",
                params![after, prefix, fetch],
            )?,
            PathLookup::Language(language) => self.collect_paths(
                "SELECT path FROM files WHERE language=?4 AND path>?1 AND substr(path,1,length(?2))=?2 ORDER BY path LIMIT ?3",
                params![after, prefix, fetch, language],
            )?,
            PathLookup::Selector(selector) => self.collect_paths(
                "SELECT f.path FROM selectors s JOIN files f ON f.id=s.file_id WHERE s.kind=?4 AND s.value=?5 AND f.path>?1 AND substr(f.path,1,length(?2))=?2 ORDER BY f.path LIMIT ?3",
                params![after, prefix, fetch, selector.kind as u8, selector.value],
            )?,
        };
        // `path > after` skips a path equal to the prefix; add it back once.
        if include_prefix && let Some(exact) = self.exact_match(lookup, prefix)? {
            paths.insert(0, exact);
            paths.truncate(limit + 1);
        }
        let next_after = (paths.len() > limit).then(|| {
            paths.truncate(limit);
            paths.last().cloned().expect("limit is positive")
        });
        Ok(PathPage { paths, next_after })
    }

    /// Every file that `lookup` names under `prefix`, as its path and language
    /// in byte order of the paths, until `visit` returns false. Returns
    /// whether it reached the last one. Rows are not collected, so the caller
    /// decides what counts and when to end.
    pub(crate) fn walk(
        &self,
        lookup: &PathLookup,
        prefix: &str,
        mut visit: impl FnMut(&str, &str) -> Result<bool>,
    ) -> Result<bool> {
        let kind;
        let (sql, values): (&str, Vec<&dyn rusqlite::ToSql>) = match lookup {
            PathLookup::Files => (
                "SELECT path, language FROM files WHERE path>=?1 ORDER BY path",
                vec![&prefix],
            ),
            PathLookup::Language(language) => (
                "SELECT path, language FROM files WHERE path>=?1 AND language=?2 ORDER BY path",
                vec![&prefix, language],
            ),
            PathLookup::Selector(selector) => {
                kind = selector.kind as u8;
                (
                    "SELECT f.path, f.language FROM selectors s JOIN files f ON f.id=s.file_id WHERE f.path>=?1 AND s.kind=?2 AND s.value=?3 ORDER BY f.path",
                    vec![&prefix, &kind, &selector.value],
                )
            }
        };
        let mut statement = self.connection.prepare_cached(sql)?;
        let mut rows = statement.query(values.as_slice())?;
        while let Some(row) = rows.next()? {
            let path = row.get_ref(0)?.as_str()?;
            // The paths of one prefix follow each other in this order.
            if !path.starts_with(prefix) {
                break;
            }
            if !visit(path, row.get_ref(1)?.as_str()?)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn exact_match(&self, lookup: &PathLookup, path: &str) -> Result<Option<String>> {
        let found = match lookup {
            PathLookup::Files => self
                .connection
                .query_row("SELECT path FROM files WHERE path=?1", [path], |row| row.get(0))
                .optional(),
            PathLookup::Language(language) => self
                .connection
                .query_row(
                    "SELECT path FROM files WHERE path=?1 AND language=?2",
                    params![path, language],
                    |row| row.get(0),
                )
                .optional(),
            PathLookup::Selector(selector) => self
                .connection
                .query_row(
                    "SELECT f.path FROM selectors s JOIN files f ON f.id=s.file_id WHERE f.path=?1 AND s.kind=?2 AND s.value=?3",
                    params![path, selector.kind as u8, selector.value],
                    |row| row.get(0),
                )
                .optional(),
        };
        found.map_err(schema::classify_index_sqlite_error)
    }

    fn collect_paths(&self, sql: &str, parameters: impl rusqlite::Params) -> Result<Vec<String>> {
        let collected = || -> rusqlite::Result<_> {
            let mut statement = self.connection.prepare_cached(sql)?;
            let rows = statement.query_map(parameters, |row| row.get::<_, String>(0))?;
            rows.collect()
        };
        collected().map_err(schema::classify_index_sqlite_error)
    }

    /// Citation units that contain every term. Returns the hits and whether
    /// more matched than `limit`.
    pub fn lexical(&self, query: &LexicalQuery) -> Result<(Vec<LexicalHit>, bool)> {
        Self::lexical_on(&self.connection, query)
    }

    pub(super) fn lexical_on(
        connection: &Connection,
        query: &LexicalQuery,
    ) -> Result<(Vec<LexicalHit>, bool)> {
        ensure!(
            (1..=MAX_LEXICAL_HITS).contains(&query.limit),
            "lexical limit out of range"
        );
        let expression = match_all(&query.terms)?;
        let paths = query
            .paths
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let order = if query.ranked {
            "bm25(fts), f.path, c.ordinal, c.stable_id"
        } else {
            "c.stable_id"
        };
        let rank = if query.ranked { "bm25(fts)" } else { "0.0" };
        let sql = format!(
            "SELECT f.path, c.ordinal, c.stable_id, c.citation, {rank} FROM fts JOIN chunks c ON c.id=fts.rowid JOIN files f ON f.id=c.file_id \
             WHERE fts MATCH ?1 AND (?2 IS NULL OR substr(f.path,1,length(?2))=?2) \
             AND (?3 IS NULL OR f.path IN (SELECT value FROM json_each(?3))) ORDER BY {order} LIMIT ?4"
        );
        let mut statement = connection.prepare_cached(&sql)?;
        let mut rows = statement.query(params![
            expression,
            query.path_prefix,
            paths,
            i64::try_from(query.limit + 1)?
        ])?;
        let mut hits = Vec::new();
        let mut more = false;
        while let Some(row) = rows.next()? {
            if hits.len() == query.limit {
                more = true;
                break;
            }
            hits.push(LexicalHit {
                path: row.get(0)?,
                ordinal: u32::try_from(row.get::<_, i64>(1)?)?,
                stable_id: digest(row.get(2)?)?,
                citation: row.get(3)?,
                rank: row.get(4)?,
            });
        }
        Ok((hits, more))
    }

    /// An unranked page of hits in `order` after `after`, so a caller can
    /// filter pages itself and continue without an offset. Returns the hits
    /// and whether more matched than `limit`.
    pub fn lexical_keyset(
        &self,
        query: &LexicalQuery,
        order: LexicalOrder,
        after: Option<&LexicalAfter>,
    ) -> Result<(Vec<LexicalHit>, bool)> {
        ensure!(
            (1..=MAX_LEXICAL_HITS).contains(&query.limit) && !query.ranked,
            "keyset lexical page needs an unranked limit in range"
        );
        let expression = match_all(&query.terms)?;
        let paths = query
            .paths
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let (keyset, ordering) = match (order, after) {
            (LexicalOrder::StableId, None) => ("1", "c.stable_id"),
            (LexicalOrder::StableId, Some(LexicalAfter::StableId { .. })) => {
                ("(c.stable_id>?5 OR (?7 AND c.stable_id=?5))", "c.stable_id")
            }
            (LexicalOrder::Path, None) => ("1", "f.path, c.ordinal"),
            (LexicalOrder::Path, Some(LexicalAfter::Path { .. })) => (
                "(f.path>?5 OR (f.path=?5 AND (c.ordinal>?6 OR (?7 AND c.ordinal=?6))))",
                "f.path, c.ordinal",
            ),
            _ => anyhow::bail!("lexical continuation does not match the page order"),
        };
        let (key, ordinal, inclusive): (Option<rusqlite::types::Value>, i64, bool) = match after {
            None => (None, 0, false),
            Some(LexicalAfter::StableId { id, inclusive }) => (
                Some(rusqlite::types::Value::Blob(id.as_bytes().to_vec())),
                0,
                *inclusive,
            ),
            Some(LexicalAfter::Path {
                path,
                ordinal,
                inclusive,
            }) => (
                Some(rusqlite::types::Value::Text(path.clone())),
                i64::from(*ordinal),
                *inclusive,
            ),
        };
        let sql = format!(
            "SELECT f.path, c.ordinal, c.stable_id, c.citation FROM fts JOIN chunks c ON c.id=fts.rowid JOIN files f ON f.id=c.file_id \
             WHERE fts MATCH ?1 AND (?2 IS NULL OR substr(f.path,1,length(?2))=?2) \
             AND (?3 IS NULL OR f.path IN (SELECT value FROM json_each(?3))) AND {keyset} \
             AND (?5 IS NULL OR 1) AND (?6 IS NULL OR 1) AND (?7 IS NULL OR 1) ORDER BY {ordering} LIMIT ?4"
        );
        let mut statement = self.connection.prepare_cached(&sql)?;
        let mut rows = statement.query(params![
            expression,
            query.path_prefix,
            paths,
            i64::try_from(query.limit + 1)?,
            key,
            ordinal,
            inclusive
        ])?;
        let mut hits = Vec::new();
        let mut more = false;
        while let Some(row) = rows.next()? {
            if hits.len() == query.limit {
                more = true;
                break;
            }
            hits.push(LexicalHit {
                path: row.get(0)?,
                ordinal: u32::try_from(row.get::<_, i64>(1)?)?,
                stable_id: digest(row.get(2)?)?,
                citation: row.get(3)?,
                rank: 0.0,
            });
        }
        Ok((hits, more))
    }

    /// Run `work` so that a long statement inside it also ends, with an
    /// interrupted error, once `stopped` says so.
    pub(crate) fn interruptible<T>(
        &self,
        stopped: impl Fn() -> bool + Send + 'static,
        work: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<T> {
        struct Clear<'a>(&'a Connection);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                // Only a connection this reader does not own refuses, and it
                // refused the handler too.
                let _ = self.0.progress_handler(0, None::<fn() -> bool>);
            }
        }
        self.connection
            .progress_handler(PROGRESS_OPERATIONS, Some(stopped))?;
        let _clear = Clear(&self.connection);
        work(self)
    }

    /// Every file as its row, path and language, from the index alone.
    pub(crate) fn each_file(
        &self,
        mut visit: impl FnMut(i64, &str, &str) -> Result<()>,
    ) -> Result<()> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT id, path, language FROM files")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let (path, language): (String, String) = (row.get(1)?, row.get(2)?);
            visit(row.get(0)?, &path, &language)?;
        }
        Ok(())
    }

    /// Whether the file of this row carries the selector.
    pub(crate) fn carries(&self, selector: &Selector, file: i64) -> Result<bool> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT 1 FROM selectors WHERE kind=?1 AND value=?2 AND file_id=?3")?;
        Ok(statement.exists(params![selector.kind as u8, selector.value, file])?)
    }

    /// The rows of the files that carry the selector, in row order and with
    /// nothing joined or sorted, until `visit` returns false.
    pub(crate) fn carriers(
        &self,
        selector: &Selector,
        mut visit: impl FnMut(i64) -> Result<bool>,
    ) -> Result<()> {
        let mut statement = self.connection.prepare_cached(
            "SELECT file_id FROM selectors WHERE kind=?1 AND value=?2 ORDER BY file_id",
        )?;
        let mut rows = statement.query(params![selector.kind as u8, selector.value])?;
        while let Some(row) = rows.next()? {
            if !visit(row.get(0)?)? {
                break;
            }
        }
        Ok(())
    }

    /// The path of one file row.
    pub(crate) fn path_of(&self, file: i64) -> Result<String> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT path FROM files WHERE id=?1")?;
        Ok(statement.query_row([file], |row| row.get(0))?)
    }

    /// The citation units of one file, as each unit's row and length: the
    /// distinct terms that the lexical index holds for it.
    pub(crate) fn file_units(
        &self,
        file: i64,
        mut visit: impl FnMut(i64, u64) -> Result<()>,
    ) -> Result<()> {
        let mut statement = self.connection.prepare_cached(
            "SELECT c.id, d.sz FROM chunks c JOIN fts_docsize d ON d.id=c.id WHERE c.file_id=?1",
        )?;
        let mut rows = statement.query([file])?;
        while let Some(row) = rows.next()? {
            visit(row.get(0)?, unit_length(row.get_ref(1)?.as_blob()?)?)?;
        }
        Ok(())
    }

    /// The rows of the units that hold every term (stored form), in row order
    /// and with nothing sorted or joined, until `visit` returns false.
    pub(crate) fn units_holding(
        &self,
        terms: &[String],
        mut visit: impl FnMut(i64) -> Result<bool>,
    ) -> Result<()> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT rowid FROM fts WHERE fts MATCH ?1")?;
        let mut rows = statement.query([match_all(terms)?])?;
        while let Some(row) = rows.next()? {
            if !visit(row.get(0)?)? {
                break;
            }
        }
        Ok(())
    }

    /// One citation unit by its row, and its length.
    pub(crate) fn unit(&self, row: i64) -> Result<(LexicalHit, u64)> {
        let mut statement = self.connection.prepare_cached(
            "SELECT f.path, c.ordinal, c.stable_id, c.citation, d.sz FROM chunks c JOIN files f ON f.id=c.file_id JOIN fts_docsize d ON d.id=c.id WHERE c.id=?1",
        )?;
        let mut rows = statement.query([row])?;
        let row = rows.next()?.context("a lexical match has no stored unit")?;
        Ok((
            LexicalHit {
                path: row.get(0)?,
                ordinal: u32::try_from(row.get::<_, i64>(1)?)?,
                stable_id: digest(row.get(2)?)?,
                citation: row.get(3)?,
                rank: 0.0,
            },
            unit_length(row.get_ref(4)?.as_blob()?)?,
        ))
    }

    /// The number of stored citation units.
    pub fn chunk_count(&self) -> Result<u64> {
        Ok(u64::try_from(self.connection.query_row(
            "SELECT count(*) FROM chunks",
            [],
            |row| row.get::<_, i64>(0),
        )?)?)
    }

    /// A caller-owned `meta` value, as stored (text or blob bytes).
    pub fn meta(&self, key: &str) -> Result<Option<Vec<u8>>> {
        use rusqlite::types::Value;
        let value: Option<Value> = self
            .connection
            .query_row("SELECT value FROM meta WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(schema::classify_index_sqlite_error)?;
        Ok(match value {
            None => None,
            Some(Value::Blob(bytes)) => Some(bytes),
            Some(Value::Text(text)) => Some(text.into_bytes()),
            Some(_) => anyhow::bail!("index meta value {key:?} is not text or bytes"),
        })
    }

    /// A caller-owned `meta` value of at most `limit` bytes. SQLite reports the
    /// stored type and length first, so an oversized value is never loaded.
    pub fn bounded_meta(&self, key: &str, limit: usize) -> Result<Option<Vec<u8>>> {
        let shape: Option<(bool, i64)> = self
            .connection
            .query_row(
                "SELECT typeof(value)='blob',length(value) FROM meta WHERE key=?1",
                [key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((blob, length)) = shape else {
            return Ok(None);
        };
        ensure!(
            blob && usize::try_from(length).is_ok_and(|length| length <= limit),
            "index meta value {key:?} is not bytes or exceeds its bound"
        );
        schema::require_meta_blob(&self.connection, key, limit).map(Some)
    }

    /// The citation stored for one chunk.
    pub fn chunk(&self, path: &str, ordinal: u32) -> Result<Option<(Sha256Digest, Vec<u8>)>> {
        self.connection
            .query_row(
                "SELECT c.stable_id,c.citation FROM chunks c JOIN files f ON f.id=c.file_id WHERE f.path=?1 AND c.ordinal=?2",
                params![path, i64::from(ordinal)],
                |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?)),
            )
            .optional()?
            .map(|(id, citation)| Ok((digest(id)?, citation)))
            .transpose()
    }

    /// The file a stable handle currently names.
    pub fn handle(&self, handle: &Handle) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row(
                "SELECT f.path FROM handles h JOIN files f ON f.id=h.file_id WHERE h.kind=?1 AND h.value=?2",
                params![handle.kind as u8, handle.value],
                |row| row.get(0),
            )
            .optional()?)
    }
}

/// Stored values, only when all four and the rules are present.
fn file_stat(
    times: [Option<i64>; 3],
    [file_id, rules]: [Option<Vec<u8>>; 2],
) -> Result<Option<FileStat>> {
    let ([Some(size), Some(modified_ns), Some(changed_ns)], Some(file_id), Some(rules)) =
        (times, file_id, rules)
    else {
        return Ok(None);
    };
    let stat = FileStat {
        size: u64::try_from(size)?,
        modified_ns,
        changed_ns,
        file_id,
        rules: digest(rules)?,
    };
    stat.validate()?;
    Ok(Some(stat))
}

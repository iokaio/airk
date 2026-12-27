// SPDX-License-Identifier: Apache-2.0
//! Tables, connection settings and the format check of the plain index store.
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

pub(super) const USER_VERSION: i64 = 5;
/// "AIRX" as a big-endian integer. The old store never sets an application id.
pub(super) const APPLICATION_ID: i64 = 0x4149_5258;

pub use airk_core::readiness::IncompatibleIndex;

const TABLES: &str = "
CREATE TABLE meta(key TEXT PRIMARY KEY, value NOT NULL) WITHOUT ROWID;
CREATE TABLE files(
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  source_hash BLOB NOT NULL CHECK(length(source_hash)=32),
  language TEXT NOT NULL,
  record BLOB NOT NULL,
  metadata BLOB NOT NULL,
  payload BLOB NOT NULL CHECK(length(payload)=32),
  stat_size INTEGER,
  stat_modified_ns INTEGER,
  stat_changed_ns INTEGER,
  stat_file_id BLOB,
  stat_rules BLOB,
  changed_sequence INTEGER NOT NULL);
CREATE INDEX files_language ON files(language, path);
CREATE INDEX files_payload ON files(payload);
CREATE TABLE payloads(
  digest BLOB PRIMARY KEY CHECK(length(digest)=32),
  raw_bytes INTEGER NOT NULL,
  encoding INTEGER NOT NULL,
  body BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE chunks(
  id INTEGER PRIMARY KEY,
  file_id INTEGER NOT NULL,
  ordinal INTEGER NOT NULL,
  stable_id BLOB NOT NULL CHECK(length(stable_id)=32),
  citation BLOB NOT NULL,
  UNIQUE(file_id, ordinal));
CREATE VIRTUAL TABLE fts USING fts5(terms, content='', contentless_delete=1,
  tokenize='ascii tokenchars ''_''');
CREATE TABLE selectors(
  kind INTEGER NOT NULL,
  value TEXT NOT NULL,
  file_id INTEGER NOT NULL,
  PRIMARY KEY(kind, value, file_id)) WITHOUT ROWID;
CREATE INDEX selectors_file ON selectors(file_id);
CREATE TABLE handles(
  kind INTEGER NOT NULL,
  value BLOB NOT NULL,
  file_id INTEGER NOT NULL,
  PRIMARY KEY(kind, value)) WITHOUT ROWID;
CREATE INDEX handles_file ON handles(file_id);
CREATE TABLE resources(key TEXT PRIMARY KEY, body BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE refusals(
  path TEXT PRIMARY KEY,
  cause TEXT NOT NULL,
  reason TEXT NOT NULL,
  stat_size INTEGER NOT NULL,
  stat_modified_ns INTEGER NOT NULL,
  stat_changed_ns INTEGER NOT NULL,
  stat_file_id BLOB NOT NULL,
  stat_rules BLOB NOT NULL) WITHOUT ROWID;
";

const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

fn configure(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "PRAGMA temp_store=MEMORY; PRAGMA cache_size=-65536; PRAGMA foreign_keys=OFF;",
    )?;
    Ok(())
}

pub(super) fn create(path: &Path) -> Result<Connection> {
    ensure!(!path.try_exists()?, "index database already exists");
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context("create index database")?;
    connection.execute_batch(
        "PRAGMA page_size=8192; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
    )?;
    connection.pragma_update(None, "application_id", APPLICATION_ID)?;
    connection.execute_batch(TABLES)?;
    connection.pragma_update(None, "user_version", USER_VERSION)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    configure(&connection)?;
    Ok(connection)
}

/// Convert a SQLite error raised directly while reading an index's own
/// `index.sqlite3` database into a typed [`super::CorruptIndex`] when it proves
/// on-disk damage, with the SQLite error below it. Transient/locking/permission/I/O/`SQLITE_SCHEMA` errors stay
/// ordinary errors so inspection refuses instead of rebuilding.
pub(crate) fn classify_index_sqlite_error(error: rusqlite::Error) -> anyhow::Error {
    if is_index_damage(&error) {
        super::CorruptIndex::proved_by("index database is corrupt", error)
    } else {
        anyhow::Error::new(error)
    }
}

/// Whether a SQLite error proves damage of the file that was read.
pub(crate) fn is_index_damage(error: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode;
    match error {
        rusqlite::Error::SqliteFailure(err, msg) => match err.code {
            ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => true,
            ErrorCode::Unknown => msg.as_deref().is_some_and(|text| {
                let lower = text.to_ascii_lowercase();
                lower.contains("no such table")
                    || lower.contains("malformed")
                    || lower.contains("not a database")
                    || lower.contains("corrupt")
            }),
            _ => false,
        },
        rusqlite::Error::FromSqlConversionFailure(..) | rusqlite::Error::InvalidColumnType(..) => {
            true
        }
        _ => false,
    }
}

fn application_id(connection: &Connection) -> Result<i64> {
    connection
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(classify_index_sqlite_error)
}

fn check_format(connection: &Connection) -> Result<()> {
    let application = application_id(connection)?;
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(classify_index_sqlite_error)?;
    if application != APPLICATION_ID || version != USER_VERSION {
        return Err(anyhow::Error::new(IncompatibleIndex));
    }
    let current: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key='format' AND value=?1)",
            [super::FORMAT],
            |row| row.get(0),
        )
        .map_err(classify_index_sqlite_error)?;
    if !current {
        return Err(IncompatibleIndex.into());
    }
    Ok(())
}

pub(super) fn open_writer(path: &Path) -> Result<Connection> {
    open_writer_with_timeout(path, BUSY_TIMEOUT)
}

pub(super) fn open_writer_nowait(path: &Path) -> Result<Connection> {
    open_writer_with_timeout(path, std::time::Duration::ZERO)
}

fn open_writer_with_timeout(path: &Path, timeout: std::time::Duration) -> Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context("open index database for writing")?;
    connection.busy_timeout(timeout)?;
    check_format(&connection)?;
    connection.execute_batch("PRAGMA synchronous=FULL;")?;
    configure(&connection)?;
    Ok(connection)
}

fn open_read_only(path: &Path) -> Result<Connection> {
    if let Ok(metadata) = std::fs::symlink_metadata(path)
        && metadata.is_file()
        && metadata.len() == 0
    {
        return Err(anyhow::Error::new(super::CorruptIndex(format!(
            "index database {} is empty",
            path.display()
        ))));
    }
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(classify_index_sqlite_error)
    .context("open index database for reading")
}

/// Select the reader family. Each reader still validates its own schema and owner.
pub(crate) fn is_legacy_database(path: &Path) -> Result<bool> {
    match application_id(&open_read_only(path)?)? {
        0 => Ok(true),
        APPLICATION_ID => Ok(false),
        _ => Err(IncompatibleIndex.into()),
    }
}

/// Whether `path` is a plain index written by a newer AIRK schema version that
/// this build must refuse rather than rebuild or downgrade.
pub(crate) fn is_future_version(path: &Path) -> Result<bool> {
    let connection = open_read_only(path)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    let app = application_id(&connection)?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(app == APPLICATION_ID && version > USER_VERSION)
}

/// Whether an AIRX database has an older schema number. Used only after a
/// retired slot's exact owner has already been proved.
pub(crate) fn is_older_plain_version(path: &Path) -> Result<bool> {
    let connection = open_read_only(path)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(application_id(&connection)? == APPLICATION_ID && (1..USER_VERSION).contains(&version))
}

/// Plain indexes written before source measurements were retired.
const PREVIOUS_USER_VERSIONS: [i64; 2] = [3, 4];

/// Whether the database is an AIRX plain index of the previous schema version
/// with this build's format marker. Anything else, a future version or another
/// program's database included, is not recognized.
pub(crate) fn is_previous_version(path: &Path) -> Result<bool> {
    let connection = open_read_only(path)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if application_id(&connection)? != APPLICATION_ID || !PREVIOUS_USER_VERSIONS.contains(&version)
    {
        return Ok(false);
    }
    let marked: Option<bool> = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key='format' AND value=?1)",
            [super::FORMAT],
            |row| row.get(0),
        )
        .ok();
    Ok(marked == Some(true))
}

/// One `meta` value of a plain index of the previous schema version, stored
/// as bytes and at most `limit` bytes long (`require_meta_blob`). An error if
/// the database is no such index, or the value is missing, of another type or
/// larger.
pub(crate) fn previous_version_meta(path: &Path, key: &str, limit: usize) -> Result<Vec<u8>> {
    ensure!(
        is_previous_version(path)?,
        "not a plain index of the previous schema version"
    );
    let connection = open_read_only(path)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    require_meta_blob(&connection, key, limit)
}

pub(super) fn open_reader(path: &Path) -> Result<Connection> {
    let connection = open_read_only(path)?;
    check_format(&connection)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    configure(&connection)?;
    Ok(connection)
}

pub(super) fn open_reader_nowait(path: &Path) -> Result<Connection> {
    let connection = open_read_only(path)?;
    connection.busy_timeout(std::time::Duration::ZERO)?;
    check_format(&connection)?;
    configure(&connection)?;
    Ok(connection)
}

pub(super) fn require_meta_blob(
    connection: &Connection,
    key: &str,
    limit: usize,
) -> Result<Vec<u8>> {
    use rusqlite::OptionalExtension;
    connection
        .query_row(
            "SELECT value FROM meta WHERE key=?1 AND typeof(value)='blob' AND length(value)<=?2",
            rusqlite::params![key, i64::try_from(limit)?],
            |row| row.get(0),
        )
        .optional()?
        .with_context(|| format!("missing, invalid or oversized repair metadata: {key}"))
}

pub(super) fn meta_blob_matches(
    connection: &Connection,
    key: &str,
    expected: &[u8],
) -> Result<bool> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM meta WHERE key=?1 AND typeof(value)='blob' AND length(value)=length(?2) AND value=?2)",
        rusqlite::params![key, expected],
        |row| row.get(0),
    )?)
}

pub(super) fn meta_integer(connection: &Connection, key: &str) -> Result<Option<i64>> {
    use rusqlite::OptionalExtension;
    connection
        .query_row("SELECT value FROM meta WHERE key=?1", [key], |row| {
            row.get(0)
        })
        .optional()
        .map_err(classify_index_sqlite_error)
}

#[cfg(test)]
pub(super) fn meta_blob(connection: &Connection, key: &str) -> Result<Option<Vec<u8>>> {
    use rusqlite::OptionalExtension;
    Ok(connection
        .query_row("SELECT value FROM meta WHERE key=?1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}

pub(super) fn set_meta(
    connection: &Connection,
    key: &str,
    value: impl rusqlite::ToSql,
) -> Result<()> {
    connection.execute(
        "INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

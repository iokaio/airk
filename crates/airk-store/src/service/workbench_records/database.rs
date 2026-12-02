// SPDX-License-Identifier: Apache-2.0
//! Installation-local SQLite admission and initialization.

use super::RepositoryAdmission;
use crate::store_fs::{SetupDirectory, SetupFileMode};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::{self, ErrorKind},
    path::Path,
    sync::LazyLock,
    time::Duration,
};

pub(super) const STORE_DIR: &str = "workbench-records";
pub(super) const DB_NAME: &str = "records.sqlite3";
const STORE_VERSION: &str = "airk.workbench.store/1";
const SCHEMA: &str = include_str!("schema.sql");
const BUSY: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct UnsupportedStoreVersion;

impl std::fmt::Display for UnsupportedStoreVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unsupported Workbench store version")
    }
}
impl std::error::Error for UnsupportedStoreVersion {}

pub(super) fn open(
    control: &Path,
    admission: &impl RepositoryAdmission,
    create: bool,
) -> Result<Option<(Connection, SetupDirectory)>> {
    let Some(pin) = admission.open_directory(OsStr::new(STORE_DIR), create)? else {
        return Ok(None);
    };
    let directory = SetupDirectory::from_file(pin)?;
    let parent = control.join(STORE_DIR);
    ensure!(
        SetupDirectory::open_canonical(&parent.canonicalize()?)?.identity()?
            == directory.identity()?,
        "Workbench store root changed"
    );
    let path = parent.join(DB_NAME);
    if !exists(&path)? {
        if !create {
            return Ok(None);
        }
        initialize(&parent, &directory, &path, admission)?;
    }
    admission.require_private_file(&path)?;
    let journal = parent.join("records.sqlite3-journal");
    if exists(&journal)?
        && let Err(error) = admission.require_private_file(&journal)
        && exists(&journal)?
    {
        return Err(error);
    }
    ensure!(
        !exists(&parent.join("records.sqlite3-wal"))?
            && !exists(&parent.join("records.sqlite3-shm"))?,
        "unexpected Workbench journal mode"
    );
    let connection = connection(&path)?;
    verify(&connection)?;
    Ok(Some((connection, directory)))
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn connection(path: &Path) -> Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    connection.busy_timeout(BUSY)?;
    connection.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA synchronous=EXTRA; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;",
    )?;
    Ok(connection)
}

fn initialize(
    parent: &Path,
    directory: &SetupDirectory,
    path: &Path,
    admission: &impl RepositoryAdmission,
) -> Result<()> {
    let stage = tempfile::Builder::new()
        .prefix(".bootstrap-")
        .disable_cleanup(true)
        .make_in(parent, |path| {
            let name = path.file_name().expect("tempfile always supplies a leaf");
            directory
                .open_file(name, SetupFileMode::CreateNew)
                .map_err(io::Error::other)
        })?;
    let stage_name = stage
        .path()
        .file_name()
        .context("missing Workbench staging leaf")?;
    let prepared = (|| -> Result<()> {
        admission.require_private_file(stage.path())?;
        let mut db = connection(stage.path())?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA)?;
        tx.commit()?;
        db.close().map_err(|(_, error)| error)?;
        stage.as_file().sync_all()?;
        Ok(())
    })();
    let published = prepared.and_then(|()| {
        match directory.publish_no_replace(
            stage_name,
            stage.as_file(),
            directory,
            OsStr::new(DB_NAME),
        ) {
            Ok(()) => Ok(()),
            // A persistence error after the rename must not look like a lost race.
            Err(_) if exists(stage.path())? && exists(path)? => Ok(()),
            Err(error) => Err(error),
        }
    });
    if exists(stage.path())? {
        directory
            .unlink_file_if_identity(stage_name, stage.as_file())
            .context("remove Workbench bootstrap staging file")?;
    }
    published
}

fn verify(db: &Connection) -> Result<()> {
    let version_table = db
        .query_row(
            "SELECT 1 FROM sqlite_schema WHERE type='table' AND name='wb_format'",
            [],
            |_| Ok(()),
        )
        .optional()?;
    if version_table.is_none() {
        return Err(UnsupportedStoreVersion.into());
    }
    let version = db
        .query_row("SELECT version FROM wb_format WHERE singleton=1", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()?;
    if version.as_deref() != Some(STORE_VERSION) {
        return Err(UnsupportedStoreVersion.into());
    }
    let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    ensure!(journal == "delete", "unexpected Workbench journal mode");
    static EXPECTED: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
        SCHEMA
            .split(';')
            .filter_map(|statement| statement.find("CREATE TABLE").map(|at| &statement[at..]))
            .map(normalize_definition)
            .collect()
    });
    let mut statement = db.prepare(
        "SELECT sql FROM sqlite_schema
         WHERE type IN ('table','trigger','view') AND name NOT GLOB 'sqlite_*'",
    )?;
    let actual = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|sql| sql.map(|s| normalize_definition(&s)))
        .collect::<rusqlite::Result<BTreeSet<_>>>()?;
    ensure!(
        actual == *EXPECTED,
        "incompatible Workbench store table layout"
    );
    Ok(())
}

fn normalize_definition(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn retained_store_layout_matches_bootstrap() {
        assert_eq!(
            super::SCHEMA,
            include_str!("../../../tests/fixtures/workbench_records/store-v1.sql")
        );
    }
}

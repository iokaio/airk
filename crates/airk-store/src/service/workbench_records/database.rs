// SPDX-License-Identifier: Apache-2.0
//! Installation-local SQLite admission and initialization.

use super::RepositoryAdmission;
use crate::store_fs::{SetupDirectory, SetupFileMode};
use airk_core::workbench_records::transfer::Refusal;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::{self, ErrorKind},
    path::Path,
    time::Duration,
};

pub(super) const STORE_DIR: &str = "workbench-records";
pub(super) const DB_NAME: &str = "records.sqlite3";
const SCHEMA: &str = include_str!("schema.sql");
const NATIVE_SCHEMA_V2: &str = include_str!("recipes-schema.sql");
const ARCHIVE_SCHEMA_V2: &str = include_str!("transfer/recipes-schema.sql");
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
    let access = if create { Access::Create } else { Access::Read };
    open_format(
        control,
        admission,
        access,
        NATIVE,
        Previous::Native(NATIVE_V1),
    )
}

#[derive(Clone, Copy)]
pub(super) struct StoreFormat {
    pub database: &'static str,
    pub marker: &'static str,
    pub version: &'static str,
    pub marker_query: &'static str,
    pub schema: &'static str,
}

const NATIVE: StoreFormat = StoreFormat {
    version: "airk.workbench.store/2",
    schema: NATIVE_SCHEMA_V2,
    ..NATIVE_V1
};
const NATIVE_V1: StoreFormat = StoreFormat {
    database: DB_NAME,
    marker: "wb_format",
    version: "airk.workbench.store/1",
    marker_query: "SELECT version FROM wb_format WHERE singleton=1",
    schema: SCHEMA,
};

#[derive(Clone, Copy)]
pub(super) enum Access {
    Read,
    WriteExisting,
    Create,
}

#[derive(Clone, Copy)]
enum Previous {
    Native(StoreFormat),
    Archive(StoreFormat),
}

pub(super) fn open_archive(
    control: &Path,
    admission: &impl RepositoryAdmission,
    access: Access,
    previous: StoreFormat,
) -> Result<Option<(Connection, SetupDirectory)>> {
    let current = StoreFormat {
        version: "airk.workbench.import-store/2",
        schema: ARCHIVE_SCHEMA_V2,
        ..previous
    };
    open_format(
        control,
        admission,
        access,
        current,
        Previous::Archive(previous),
    )
}

fn open_format(
    control: &Path,
    admission: &impl RepositoryAdmission,
    access: Access,
    format: StoreFormat,
    previous: Previous,
) -> Result<Option<(Connection, SetupDirectory)>> {
    let create = matches!(access, Access::Create);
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
    let path = parent.join(format.database);
    if !exists(&path)? {
        if !create {
            return Ok(None);
        }
        initialize(&parent, &directory, &path, admission, format)?;
    }
    admission
        .require_private_file(&path)
        .context("admit Workbench database file")?;
    let journal = parent.join(format!("{}-journal", format.database));
    require_private_journal(&journal, || admission.require_private_file(&journal))?;
    ensure!(
        !exists(&parent.join(format!("{}-wal", format.database)))?
            && !exists(&parent.join(format!("{}-shm", format.database)))?,
        "unexpected Workbench journal mode"
    );
    let mut connection = connection(&path)?;
    if verify(&connection, format).is_err() {
        let prior = match previous {
            Previous::Native(prior) | Previous::Archive(prior) => prior,
        };
        if matches!(access, Access::Read) {
            if verify(&connection, prior).is_err() {
                // A concurrent writer may have replaced the layout between reads.
                verify(&connection, format)?;
            }
        } else {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if verify(&tx, format).is_err() {
                verify(&tx, prior)?;
                match previous {
                    Previous::Native(_) => {
                        migrate(
                            &tx,
                            format,
                            &["wb_class_policy", "wb_record", "wb_recipe_removed"],
                        )?;
                    }
                    Previous::Archive(_) => {
                        reset_archive(&tx, format)?;
                        verify(&tx, format)?;
                        tx.commit()?;
                        return Err(Refusal::ImportArchiveReset.into());
                    }
                }
                verify(&tx, format)?;
            }
            tx.commit()?;
        }
    }
    Ok(Some((connection, directory)))
}

fn reset_archive(db: &Connection, format: StoreFormat) -> Result<()> {
    db.execute_batch(
        "PRAGMA secure_delete=ON;
         DROP TABLE wb_import_removed;
         DROP TABLE wb_import_item;
         DROP TABLE wb_import_root;
         DROP TABLE wb_import_origin;
         DROP TABLE wb_import_format;",
    )?;
    db.execute_batch(format.schema)?;
    Ok(())
}

fn migrate(db: &Connection, format: StoreFormat, tables: &[&str]) -> Result<()> {
    for table in tables {
        let prefix = format!("CREATE TABLE {table} (");
        let definition = format
            .schema
            .split(';')
            .find_map(|statement| statement.find(&prefix).map(|start| &statement[start..]))
            .context("missing Workbench migration table definition")?;
        let exists = db
            .query_row(
                "SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                [table],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !exists {
            db.execute_batch(definition)?;
            continue;
        }
        // Names and definitions are compile-time layout data. The replacement
        // retains the column order and copies exact payload and digest bytes.
        db.execute_batch(&format!(
            "ALTER TABLE {table} RENAME TO {table}_previous;
             {definition};
             INSERT INTO {table} SELECT * FROM {table}_previous;
             DROP TABLE {table}_previous;"
        ))?;
    }
    db.execute(
        &format!(
            "UPDATE {} SET version = ?1 WHERE singleton = 1",
            format.marker
        ),
        [format.version],
    )?;
    Ok(())
}

fn require_private_journal(path: &Path, mut check: impl FnMut() -> Result<()>) -> Result<()> {
    if !exists(path)? {
        return Ok(());
    }
    if check().is_ok() || !exists(path)? {
        return Ok(());
    }
    // An append may retire one journal and create the next between
    // the path and handle observations. Recheck the current entry with
    // the full private-file policy. A persistent refusal remains a refusal.
    match check() {
        Err(_) if !exists(path)? => Ok(()),
        other => other.context("admit Workbench rollback journal"),
    }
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
    format: StoreFormat,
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
        tx.execute_batch(format.schema)?;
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
            OsStr::new(format.database),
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

fn verify(db: &Connection, format: StoreFormat) -> Result<()> {
    let version_table = db
        .query_row(
            "SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1",
            [format.marker],
            |_| Ok(()),
        )
        .optional()?;
    if version_table.is_none() {
        return Err(UnsupportedStoreVersion.into());
    }
    let version = db
        .query_row(format.marker_query, [], |r| r.get::<_, String>(0))
        .optional()?;
    if version.as_deref() != Some(format.version) {
        return Err(UnsupportedStoreVersion.into());
    }
    let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    ensure!(journal == "delete", "unexpected Workbench journal mode");
    let expected = format
        .schema
        .split(';')
        .filter_map(|statement| statement.find("CREATE TABLE").map(|at| &statement[at..]))
        .map(normalize_definition)
        .collect::<BTreeSet<_>>();
    let mut statement = db.prepare(
        "SELECT sql FROM sqlite_schema
         WHERE type IN ('table','trigger','view') AND name NOT GLOB 'sqlite_*'",
    )?;
    let actual = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|sql| sql.map(|s| normalize_definition(&s)))
        .collect::<rusqlite::Result<BTreeSet<_>>>()?;
    ensure!(
        actual == expected,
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
    fn workbench_journal_rechecks_current_entry_and_refuses_persistent_failure()
    -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let journal = temp.path().join("records.sqlite3-journal");
        std::fs::write(&journal, b"first journal")?;
        let mut checks = 0;
        super::require_private_journal(&journal, || {
            checks += 1;
            if checks == 1 {
                std::fs::remove_file(&journal)?;
                std::fs::write(&journal, b"next journal")?;
                anyhow::bail!("previous journal handle retired");
            }
            assert_eq!(std::fs::read(&journal)?, b"next journal");
            Ok(())
        })?;
        assert_eq!(checks, 2);
        assert!(
            super::require_private_journal(&journal, || anyhow::bail!("private file refusal"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn retained_store_layout_matches_bootstrap() {
        assert_eq!(
            super::SCHEMA,
            include_str!("../../../tests/fixtures/workbench_records/store-v1.sql")
        );
        assert_eq!(
            super::NATIVE_SCHEMA_V2,
            include_str!("../../../tests/fixtures/workbench_records/store-v2.sql")
        );
        assert_eq!(
            super::ARCHIVE_SCHEMA_V2,
            include_str!("../../../tests/fixtures/workbench_records/import-store-v2.sql")
        );
    }
}

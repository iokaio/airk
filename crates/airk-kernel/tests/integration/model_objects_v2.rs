// SPDX-License-Identifier: Apache-2.0
//! A lexical generation requires no model assets and refuses obsolete index schemas.
use airk_core::SearchQuery;
use airk_kernel::Kernel;
use airk_store::FileStore;
use anyhow::Result;
use std::fs;

fn unlinked_tempdir() -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
}

fn query() -> SearchQuery {
    SearchQuery {
        text: "login".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 8192,
    }
}
#[test]
fn lexical_only_generation_has_no_model_objects_or_model_requirement() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = unlinked_tempdir()?;
    fs::write(
        source.path().join("original.txt"),
        "login original lexical evidence\n",
    )?;
    let kernel = Kernel::open(source.path(), Some(data.path().into()))?;
    kernel.index()?;
    let store = FileStore::new(data.path().join("collections-1.2/default"));
    assert!(!store.directory().join("generations").exists());
    assert!(!store.directory().join("objects/models").exists());
    assert!(!kernel.search(&query())?.hits.is_empty());
    Ok(())
}

#[test]
fn obsolete_database_version_is_rejected_before_reads_or_updates() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = unlinked_tempdir()?;
    fs::write(source.path().join("original.txt"), "original evidence")?;
    let kernel = Kernel::open(source.path(), Some(data.path().into()))?;
    kernel.index()?;
    assert_eq!(
        kernel.read_file("original.txt", 1, 1, 4096)?.hits[0].text,
        "original evidence"
    );
    let path = data.path().join("collections-1.2/default/index.sqlite3");
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.execute_batch("PRAGMA user_version=1")?;
    assert!(
        kernel
            .search(&query())
            .unwrap_err()
            .is::<airk_store::index::IncompatibleIndex>()
    );
    assert!(kernel.index().is_err());
    assert!(Kernel::open(source.path(), Some(data.path().into())).is_err());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?,
        1
    );
    assert_eq!(
        fs::read_to_string(source.path().join("original.txt"))?,
        "original evidence"
    );
    Ok(())
}

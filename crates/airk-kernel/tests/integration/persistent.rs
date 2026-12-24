// SPDX-License-Identifier: Apache-2.0
use super::current_inspection::read_current;
use airk_core::SearchQuery;
use airk_kernel::Kernel;
use anyhow::Result;
use std::fs;

fn unlinked_tempdir() -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
}

fn query(text: &str) -> SearchQuery {
    SearchQuery {
        text: text.into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    }
}

#[test]
fn damaged_plain_fts_fails_at_its_integrity_boundary() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = unlinked_tempdir()?;
    fs::write(root.path().join("test.txt"), "needle\n")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.index()?;
    let store = airk_store::FileStore::new(data.path().join("collections-1.2/default"));
    let lock = store.lock()?;
    assert_eq!(
        read_current(&store)?.verify_plain_snapshot(&store, &lock)?,
        0
    );
    let db = rusqlite::Connection::open(store.directory().join("index.sqlite3"))?;
    let (id, block): (i64, Vec<u8>) = db.query_row(
        "SELECT id,block FROM fts_data WHERE id>10 ORDER BY id DESC LIMIT 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    db.execute("DELETE FROM fts_data WHERE id=?1", [id])?;
    let detected = read_current(&store)?
        .verify_plain_snapshot(&store, &lock)
        .unwrap_err();
    assert!(
        detected.is::<airk_store::current::PrivateIntegrityFailure>(),
        "{detected:#}"
    );
    db.execute(
        "INSERT INTO fts_data(id,block) VALUES(?1,?2)",
        rusqlite::params![id, block],
    )?;
    assert_eq!(
        read_current(&store)?.verify_plain_snapshot(&store, &lock)?,
        0
    );
    drop(lock);
    assert_eq!(
        kernel.search(&query("needle"))?.hits[0].citation.path,
        "test.txt"
    );
    Ok(())
}

#[test]
fn warm_and_fresh_reads_refuse_changed_retained_payloads() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = unlinked_tempdir()?;
    fs::write(root.path().join("a.txt"), "authenticate")?;
    fs::write(root.path().join("b.txt"), "invoice")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.index()?;
    let before = kernel.search(&query("authenticate"))?;
    let store = airk_store::FileStore::new(data.path().join("collections-1.2/default"));
    let reopened = Kernel::open(root.path(), Some(data.path().into()))?;
    let db = rusqlite::Connection::open(store.directory().join("index.sqlite3"))?;
    let (digest, encoding, body): (Vec<u8>, u8, Vec<u8>) = db.query_row(
        "SELECT p.digest,p.encoding,p.body FROM payloads p JOIN files f ON p.digest=f.payload WHERE f.path='a.txt'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    db.execute(
        "UPDATE payloads SET encoding=0,body=zeroblob(raw_bytes) WHERE digest=?1",
        [&digest],
    )?;
    for observed in [&kernel, &reopened] {
        let error = observed.read_file("a.txt", 1, 1, 4096).unwrap_err();
        assert!(
            error.is::<airk_store::current::PrivateIntegrityFailure>(),
            "{error:#}"
        );
    }
    db.execute(
        "UPDATE payloads SET encoding=?1,body=?2 WHERE digest=?3",
        rusqlite::params![encoding, body, digest],
    )?;
    assert_eq!(
        kernel.read_file("a.txt", 1, 1, 4096)?.hits[0].text,
        "authenticate"
    );
    assert_eq!(
        kernel.search(&query("authenticate"))?.publication,
        before.publication
    );
    Ok(())
}

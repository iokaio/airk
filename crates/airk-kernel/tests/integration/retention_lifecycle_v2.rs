// SPDX-License-Identifier: Apache-2.0
//! Current object ownership replaces generation-retention policy and idle leases.
use super::current_inspection::{InspectCurrent, read_current};
use airk_kernel::Kernel;
use airk_store::FileStore;
use anyhow::Result;
use std::fs;

#[test]
fn two_hundred_current_edits_reach_object_and_database_plateau() -> Result<()> {
    let root = tempfile::tempdir()?;
    let other_root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    let other = Kernel::open_collection(other_root.path(), Some(data.path().into()), "other")?;
    fs::write(
        other_root.path().join("other.txt"),
        "independent immutable source",
    )?;
    other.index()?;
    let other_token = other.status()?.publication.unwrap().token;
    let directory = data.path().join("collections-1.2/default");
    let mut steady_bytes = 0;
    for index in 0..200 {
        let text = format!("original evidence edit {index:03} amber cedar forest river\n");
        fs::write(root.path().join("note.txt"), &text)?;
        kernel.index()?;
        assert_eq!(kernel.read_file("note.txt", 1, 1, 8192)?.hits[0].text, text);
        // The plain index (3f3baa75a) holds sources, artifacts and metadata
        // as rows of `index.sqlite3` and writes no object files for them.
        for objects in ["objects/sources", "objects/artifacts", "current-metadata"] {
            assert!(
                !directory.join(objects).try_exists()?,
                "{objects}, edit {index}"
            );
        }
        let database = rusqlite::Connection::open_with_flags(
            directory.join("index.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        for (rows, query, expected) in [
            ("files", "SELECT count(*) FROM files", 1),
            ("payloads", "SELECT count(*) FROM payloads", 1),
            (
                "chunk owners",
                "SELECT count(DISTINCT file_id) FROM chunks",
                1,
            ),
            (
                "orphan chunks",
                "SELECT count(*) FROM chunks WHERE file_id NOT IN (SELECT id FROM files)",
                0,
            ),
        ] {
            let count: i64 = database.query_row(query, [], |row| row.get(0))?;
            assert_eq!(count, expected, "{rows}, edit {index}");
        }
        drop(database);
        assert_eq!(
            fs::read_dir(&directory)?
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with("lexical-"))
                .count(),
            0
        );
        let bytes = fs::metadata(directory.join("index.sqlite3"))?.len();
        if index == 100 {
            steady_bytes = bytes;
        }
        if index > 100 {
            assert!(
                bytes <= steady_bytes + (1 << 20),
                "database failed to reach a bounded plateau"
            );
        }
    }
    let token = kernel.status()?.publication.unwrap().token;
    assert_eq!(kernel.maintain_current()?.removed_files, 0);
    assert_eq!(kernel.status()?.publication.unwrap().token, token);
    assert_eq!(other.status()?.publication.unwrap().token, other_token);
    assert_eq!(
        fs::read_to_string(other_root.path().join("other.txt"))?,
        "independent immutable source"
    );
    Ok(())
}

#[test]
fn corrupt_live_ownership_refuses_cleanup_without_deleting_unowned_objects() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(
        root.path().join("note.txt"),
        "authenticated current original source",
    )?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.index()?;
    let store = FileStore::new(data.path().join("collections-1.2/default"));
    let observation = store.current_test_catalog()?.unwrap();
    let directory = store.directory().join("objects/models");
    fs::create_dir_all(&directory)?;
    let orphan = directory.join("b".repeat(64));
    fs::write(&orphan, b"orphan model fixture")?;
    let database = rusqlite::Connection::open_with_flags(
        store.directory().join("index.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    let saved: Vec<u8> = database.query_row(
        "SELECT value FROM meta WHERE key='collection_state'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        database.execute(
            "UPDATE meta SET value=?1 WHERE key='collection_state'",
            [b"{".as_slice()],
        )?,
        1
    );
    let failure = kernel.maintain_current().unwrap_err();
    assert!(failure.is::<serde_json::Error>(), "{failure:#}");
    assert_eq!(fs::read(&orphan)?, b"orphan model fixture");
    assert_eq!(
        database.execute(
            "UPDATE meta SET value=?1 WHERE key='collection_state'",
            [&saved],
        )?,
        1
    );
    drop(database);
    assert_eq!(
        read_current(&store)?.head().sequence,
        observation.token.generation
    );
    let read = read_current(&store)?;
    let deferred = kernel.maintain_current()?;
    assert!(deferred.pending);
    assert_eq!(deferred.removed_files, 0);
    assert!(orphan.exists());
    drop(read);
    assert_eq!(kernel.maintain_current()?.removed_files, 1);
    assert!(!orphan.exists());
    assert_eq!(
        kernel.status()?.publication.unwrap().token,
        observation.token
    );
    Ok(())
}

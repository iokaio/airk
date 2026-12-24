// SPDX-License-Identifier: Apache-2.0
//! Production FTS5 query semantics and the explicit rebuild boundary.
use airk_core::SearchQuery;
use airk_kernel::Kernel;
use anyhow::{Context, Result};
use std::fs;

#[test]
fn verify_rejects_missing_plain_fts_even_when_query_returns_no_match() -> Result<()> {
    let root = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join("source.md"), "VerifiedNeedle evidence")?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let query = SearchQuery {
        text: "VerifiedNeedle".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    assert_eq!(kernel.search(&query)?.hits.len(), 1);
    let store = airk_store::FileStore::new(state.path().join("collections-1.2/default"));
    let root_id = root.path().canonicalize()?.to_string_lossy().into_owned();
    let scope = store
        .current_scope(&root_id, "default")?
        .context("plain scope missing")?;
    let database = store.directory().join("index.sqlite3");
    let lock = store.lock()?;
    let before = store.current_read(&scope)?;
    assert_eq!(before.verify_plain_snapshot(&store, &lock)?, 0);
    drop(before);
    let db = rusqlite::Connection::open(database)?;
    db.execute("INSERT INTO fts(fts) VALUES('delete-all')", [])?;
    drop(db);

    let damaged = store.current_read(&scope)?;
    let error = damaged.verify_plain_snapshot(&store, &lock).unwrap_err();
    assert!(
        error.is::<airk_store::current::PrivateIntegrityFailure>(),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn fts_preserves_identifiers_unicode_literal_scope_and_incremental_replacement() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::create_dir(root.path().join("%_[x]"))?;
    fs::write(
        root.path().join("%_[x]/first.md"),
        "# Evidence\nCamelCase café λ\n",
    )?;
    fs::write(
        root.path().join("second.md"),
        "# Evidence\nCamelCase other\n",
    )?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    assert_eq!(kernel.status()?.lexical_backend, "sqlite-fts5-current");
    let query = |text: &str, prefix: Option<&str>, limit| SearchQuery {
        text: text.into(),
        path_prefix: prefix.map(str::to_owned),
        limit,
        max_bytes: 4096,
    };
    for text in ["CamelCase", "camel case", "café λ", "\"CamelCase\" OR"] {
        let hits = kernel.search(&query(text, Some("%_[x]/"), 10))?;
        if text.contains("OR") {
            assert!(
                hits.hits.is_empty(),
                "FTS operators must remain literal query terms"
            );
        } else {
            assert_eq!(hits.hits.len(), 1);
            assert_eq!(hits.hits[0].citation.path, "%_[x]/first.md");
        }
    }
    assert!(
        kernel.search(&query("cafe", None, 10))?.hits.is_empty(),
        "do not introduce accent folding"
    );
    assert!(
        kernel
            .search(&query("CamelCase", Some("%_[X]/"), 10))?
            .hits
            .is_empty(),
        "path scope stays case sensitive"
    );
    let bounded = kernel.search(&query("CamelCase", None, 1))?;
    assert_eq!(bounded.hits.len(), 1);
    assert!(bounded.truncated);
    fs::write(
        root.path().join("%_[x]/first.md"),
        "# Replacement\nNewIdentifier\n",
    )?;
    fs::remove_file(root.path().join("second.md"))?;
    kernel.index()?;
    assert!(
        kernel
            .search(&query("CamelCase", None, 10))?
            .hits
            .is_empty()
    );
    assert_eq!(
        kernel.search(&query("NewIdentifier", None, 10))?.hits.len(),
        1
    );
    let database = state.path().join("collections-1.2/default/index.sqlite3");
    let connection = rusqlite::Connection::open_with_flags(
        database,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    connection.execute(
        "INSERT INTO fts(fts, rank) VALUES('integrity-check', 0)",
        [],
    )?;
    assert_eq!(
        connection.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
        5
    );
    assert!(
        !state
            .path()
            .join("collections-1.2/default/lexical-0")
            .exists()
    );
    Ok(())
}

#[test]
fn explicit_full_rebuild_replaces_old_state_with_bound_empty_policy() -> Result<()> {
    let root = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join("source.md"), "Current source evidence")?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let directory = state.path().join("collections-1.2/default");
    let owner = directory.join("current-owner.json");
    let bytes = fs::read(&owner)?;
    let header: serde_json::Value = serde_json::from_slice(&bytes)?;
    let scope = serde_json::from_value(header["scope"].clone())?;
    drop(kernel);
    fs::remove_file(directory.join("index.sqlite3"))?;
    let legacy = directory.join("current.sqlite3");
    let connection = rusqlite::Connection::open(&legacy)?;
    connection.execute_batch("CREATE TABLE captured(id INTEGER PRIMARY KEY);")?;
    drop(connection);
    let old_database_bytes = fs::read(&legacy)?;
    fs::create_dir(directory.join("lexical-0"))?;
    fs::write(
        directory.join("lexical-0/meta.json"),
        "old derived lexical state",
    )?;
    fs::write(directory.join("unrelated-settings.json"), "preserve me")?;
    let store = airk_store::FileStore::new(directory.clone());
    assert!(
        store
            .current_read(&scope)
            .err()
            .is_some_and(|error| error.is::<airk_store::index::IncompatibleIndex>())
    );
    assert_eq!(fs::read(&owner)?, bytes);
    assert_eq!(fs::read(&legacy)?, old_database_bytes);
    let rebuilding =
        Kernel::open_collection_for_diagnostics(root.path(), Some(state.path().into()), "default")?;
    for error in [
        rebuilding.prepare_full_rebuild().unwrap_err(),
        rebuilding.reindex().unwrap_err(),
        rebuilding.index().unwrap_err(),
        rebuilding
            .initialize()
            .err()
            .context("initialize accepted unknown authority")?,
    ] {
        assert!(
            error.is::<airk_kernel::SourcePolicyReadUnavailable>(),
            "{error:#}"
        );
    }
    assert_eq!(fs::read(&owner)?, bytes);
    assert_eq!(fs::read(&legacy)?, old_database_bytes);
    assert_eq!(
        fs::read_to_string(directory.join("lexical-0/meta.json"))?,
        "old derived lexical state"
    );
    // The isolated fixture created an empty-policy index. Its native owner
    // supplies that authority; damaged metadata alone cannot establish absence.
    let rebuilding = rebuilding.with_expected_source_policy(None)?;
    assert!(rebuilding.prepare_full_rebuild()?);
    assert!(!rebuilding.prepare_full_rebuild()?);
    rebuilding.reindex()?;
    assert!(!rebuilding.prepare_full_rebuild()?);
    assert_eq!(rebuilding.status()?.files, 1);
    assert!(!directory.join("lexical-0").exists());
    assert!(!legacy.exists());
    assert!(!directory.join("fts5-rebuild.json").exists());
    assert_eq!(
        fs::read_to_string(directory.join("unrelated-settings.json"))?,
        "preserve me"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("source.md"))?,
        "Current source evidence"
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&owner)?)?["version"],
        126
    );
    // Native scheduled --full records the intent before the worker prepares it.
    fs::remove_file(directory.join("index.sqlite3"))?;
    fs::write(&legacy, old_database_bytes)?;
    rebuilding.scheduled_index(true, false)?;
    assert!(!legacy.exists());
    assert_eq!(rebuilding.status()?.files, 1);
    Ok(())
}

/// A plain index from either retired schema version is no index this build
/// reads. Ordinary indexing refuses it and leaves it as it is; an explicit
/// rebuild removes it and creates a new one.
#[test]
fn a_plain_index_of_the_previous_schema_is_rebuilt_only_on_request() -> Result<()> {
    for predecessor in [3, 4] {
        rebuild_previous_plain_index(predecessor)?;
    }
    Ok(())
}

fn rebuild_previous_plain_index(predecessor: i64) -> Result<()> {
    let root = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join("source.md"), "Current source evidence")?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    drop(kernel);
    let directory = state.path().join("collections-1.2/default");
    let database = directory.join("index.sqlite3");
    let user_version = |connection: &rusqlite::Connection| -> Result<i64> {
        Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
    };
    let connection = rusqlite::Connection::open(&database)?;
    assert_eq!(user_version(&connection)?, 5);
    if predecessor == 4 {
        connection.execute(
            "INSERT INTO resources(key, body) VALUES(?1, ?2)",
            rusqlite::params![
                "source-measurement/source.md",
                b"retired measurement".as_slice()
            ],
        )?;
    }
    connection.pragma_update(None, "user_version", predecessor)?;
    connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    drop(connection);
    fs::write(directory.join("unrelated-settings.json"), "preserve me")?;
    let previous = fs::read(&database)?;
    let store = airk_store::FileStore::new(directory.clone());
    assert!(store.plain_previous_version()?);
    assert!(!store.plain_old_format()?);

    let ordinary = Kernel::open(root.path(), Some(state.path().into())).and_then(|k| k.index());
    assert!(ordinary.is_err(), "ordinary indexing refuses it");
    assert_eq!(fs::read(&database)?, previous, "and leaves it unchanged");

    let rebuilding =
        Kernel::open_collection_for_diagnostics(root.path(), Some(state.path().into()), "default")?
            .with_expected_source_policy(None)?;
    assert!(rebuilding.prepare_full_rebuild()?);
    assert!(!database.exists(), "the old index is gone");
    assert!(!rebuilding.prepare_full_rebuild()?);
    rebuilding.reindex()?;
    assert_eq!(rebuilding.status()?.files, 1);
    assert!(!store.plain_previous_version()?);
    assert_eq!(user_version(&rusqlite::Connection::open(&database)?)?, 5);
    assert_eq!(
        fs::read_to_string(directory.join("unrelated-settings.json"))?,
        "preserve me"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("source.md"))?,
        "Current source evidence"
    );
    Ok(())
}

/// A valid plain index of the previous schema version whose own stored scope
/// names another incarnation or another collection, placed in this
/// collection's directory, is not this collection's to remove: ordinary
/// indexing and an explicit rebuild both leave it and its SQLite files.
#[test]
fn a_previous_version_index_of_another_scope_is_kept() -> Result<()> {
    for case in ["another incarnation", "another collection"] {
        let root = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
        let state = tempfile::tempdir()?;
        fs::write(root.path().join("source.md"), "Current source evidence")?;
        let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        drop(kernel);
        let directory = state.path().join("collections-1.2/default");
        let database = directory.join("index.sqlite3");
        let connection = rusqlite::Connection::open(&database)?;
        let stored: Vec<u8> =
            connection.query_row("SELECT value FROM meta WHERE key='scope'", [], |row| {
                row.get(0)
            })?;
        let own: airk_store::current::CurrentScope = serde_json::from_slice(&stored)?;
        let mut other = own.clone();
        match case {
            "another incarnation" => {
                other.incarnation = airk_core::identity::Incarnation::from_bytes([9; 16]);
            }
            _ => other.collection = "other".into(),
        }
        assert_ne!(other, own, "{case}");
        connection.execute(
            "UPDATE meta SET value=?1 WHERE key='scope'",
            [serde_json::to_vec(&other)?],
        )?;
        connection.pragma_update(None, "user_version", 3)?;
        connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        drop(connection);
        let store = airk_store::FileStore::new(directory.clone());
        assert!(
            store.plain_previous_version()?,
            "{case}: a valid predecessor"
        );
        let sqlite_files = || -> Result<Vec<String>> {
            let mut names = Vec::new();
            for entry in fs::read_dir(&directory)? {
                let name = entry?.file_name().to_string_lossy().into_owned();
                if name.starts_with("index.sqlite3") {
                    names.push(name);
                }
            }
            names.sort();
            Ok(names)
        };
        let files = sqlite_files()?;
        let kept = fs::read(&database)?;

        let ordinary = Kernel::open(root.path(), Some(state.path().into())).and_then(|k| k.index());
        assert!(ordinary.is_err(), "{case}: ordinary indexing refuses it");
        assert_eq!(
            fs::read(&database)?,
            kept,
            "{case}: after ordinary indexing"
        );

        let rebuilding = Kernel::open_collection_for_diagnostics(
            root.path(),
            Some(state.path().into()),
            "default",
        )?
        .with_expected_source_policy(None)?;
        assert!(
            rebuilding.prepare_full_rebuild().is_err(),
            "{case}: a rebuild refuses to remove it"
        );
        assert!(rebuilding.reindex().is_err(), "{case}: and does not index");
        assert_eq!(fs::read(&database)?, kept, "{case}: after a rebuild");
        let after = sqlite_files()?;
        assert!(
            files.iter().all(|name| after.contains(name)),
            "{case}: {files:?} kept, {after:?}"
        );
    }
    Ok(())
}

/// A database of a later schema version, or another program's database, is
/// not recognized: neither ordinary indexing nor an explicit rebuild removes
/// or changes it.
#[test]
fn an_unknown_index_database_is_never_removed() -> Result<()> {
    for (case, pragma, value) in [
        ("a later version", "user_version", 99_i64),
        ("another program", "application_id", 0x1234_5678),
    ] {
        let root = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
        let state = tempfile::tempdir()?;
        fs::write(root.path().join("source.md"), "Current source evidence")?;
        let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        drop(kernel);
        let database = state.path().join("collections-1.2/default/index.sqlite3");
        let connection = rusqlite::Connection::open(&database)?;
        connection.pragma_update(None, pragma, value)?;
        connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        drop(connection);
        let unknown = fs::read(&database)?;

        let ordinary = Kernel::open(root.path(), Some(state.path().into())).and_then(|k| k.index());
        assert!(ordinary.is_err(), "{case}: ordinary indexing refuses it");
        assert_eq!(
            fs::read(&database)?,
            unknown,
            "{case}: after ordinary indexing"
        );

        let rebuilt = Kernel::open_collection_for_diagnostics(
            root.path(),
            Some(state.path().into()),
            "default",
        )
        .and_then(|k| k.with_expected_source_policy(None))
        .and_then(|k| {
            let _ = k.prepare_full_rebuild();
            k.reindex()
        });
        assert!(rebuilt.is_err(), "{case}: a rebuild refuses it");
        assert_eq!(fs::read(&database)?, unknown, "{case}: after a rebuild");
    }
    Ok(())
}

#[test]
fn interrupted_fts_rebuild_resumes_with_or_without_an_owner_header() -> Result<()> {
    #[derive(serde::Serialize)]
    struct Marker {
        version: u32,
        scope: airk_store::current::CurrentScope,
    }
    for owner_survives in [false, true] {
        let root = tempfile::tempdir()?;
        let state = tempfile::tempdir()?;
        fs::write(root.path().join("source.md"), "Recovery source evidence")?;
        let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let directory = state.path().join("collections-1.2/default");
        let owner: serde_json::Value =
            serde_json::from_slice(&fs::read(directory.join("current-owner.json"))?)?;
        fs::write(
            directory.join("fts5-rebuild.json"),
            serde_json::to_vec(&Marker {
                version: 1,
                scope: serde_json::from_value(owner["scope"].clone())?,
            })?,
        )?;
        if owner_survives {
            let owner_path = directory.join("current-owner.json");
            fs::write(
                &owner_path,
                fs::read_to_string(&owner_path)?.replacen("\"version\":126", "\"version\":120", 1),
            )?;
        } else {
            fs::remove_file(directory.join("current-owner.json"))?;
        }
        drop(kernel);
        assert!(Kernel::open(root.path(), Some(state.path().into())).is_err());
        let rebuilding = Kernel::open_collection_for_diagnostics(
            root.path(),
            Some(state.path().into()),
            "default",
        )?;
        assert!(
            rebuilding
                .prepare_full_rebuild()
                .unwrap_err()
                .is::<airk_kernel::SourcePolicyReadUnavailable>()
        );
        let rebuilding = rebuilding.with_expected_source_policy(None)?;
        rebuilding.scheduled_index(true, false)?;
        assert_eq!(rebuilding.status()?.files, 1);
        assert!(!directory.join("fts5-rebuild.json").exists());
    }
    Ok(())
}

#[test]
fn compatible_rebuild_preparation_does_not_take_the_reader_gate() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join("file.txt"), "fixture")?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let directory = state.path().join("collections-1.2/default");
    let owner: serde_json::Value =
        serde_json::from_slice(&fs::read(directory.join("current-owner.json"))?)?;
    let scope = serde_json::from_value(owner["scope"].clone())?;
    let store = airk_store::FileStore::new(directory);
    let reader = store.current_read(&scope)?;
    assert!(!kernel.prepare_full_rebuild()?);
    assert_eq!(reader.token()?.sequence, kernel.status()?.generation);
    Ok(())
}

#[test]
fn plain_fts_grows_to_index_larger_retained_input() -> Result<()> {
    let root = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join("small.txt"), "initial")?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let connection = rusqlite::Connection::open_with_flags(
        state.path().join("collections-1.2/default/index.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let file_pages = || connection.query_row("PRAGMA page_count", [], |row| row.get::<_, i64>(0));
    let before = file_pages()?;
    let source = (0..16000).map(|i| format!("CapacityNeedle item{i} original evidence with enough retained text to grow admission.\n")).collect::<String>();
    fs::write(root.path().join("large.txt"), source)?;
    kernel.index()?;
    assert!(file_pages()? > before);
    let hits = kernel.search(&SearchQuery {
        text: "CapacityNeedle".into(),
        path_prefix: None,
        limit: 1,
        max_bytes: 1024,
    })?;
    assert_eq!(hits.hits.len(), 1);
    assert_eq!(hits.hits[0].citation.path, "large.txt");
    assert!(hits.hits[0].text.contains("CapacityNeedle"));
    Ok(())
}

#[test]
fn retired_rollback_journal_requires_reset_and_preserves_files() -> Result<()> {
    use airk_store::service::collection::Collection;

    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let source = base.join("source");
    let data = base.join("data");
    fs::create_dir(&source)?;
    let original = b"captured immutable source\n";
    fs::write(source.join("captured.txt"), original)?;
    let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "fixture")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let collection =
        Collection::existing(&data, source.to_str().context("source path")?, "fixture")?;
    let store = collection.selected_store()?;
    let database = store.directory().join("index.sqlite3");
    let main_bytes = fs::read(&database)?;
    let journal = store.directory().join("current.sqlite3-journal");
    let legacy = [0x12u8; 512];
    fs::write(&journal, legacy)?;
    drop(kernel);

    let diagnostic =
        Kernel::open_service_collection_for_diagnostics(&source, Some(data), "fixture")?;
    for error in [
        diagnostic.service_recovery_required().unwrap_err(),
        diagnostic.recover_service_publication().unwrap_err(),
        diagnostic
            .read_file("captured.txt", 1, 1, 4096)
            .unwrap_err(),
    ] {
        assert!(
            error.is::<airk_store::index::IncompatibleIndex>(),
            "{error:#}"
        );
    }
    assert_eq!(fs::read(&database)?, main_bytes);
    assert_eq!(fs::read(&journal)?, legacy);
    assert_eq!(fs::read(source.join("captured.txt"))?, original);
    Ok(())
}

mod file_check_measurement;

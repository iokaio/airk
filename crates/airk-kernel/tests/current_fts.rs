// SPDX-License-Identifier: Apache-2.0
//! Production FTS5 query semantics and the explicit rebuild boundary.
use airk_core::SearchQuery;
use airk_kernel::Kernel;
use anyhow::{Context, Result};
use std::fs;

#[test]
fn warm_search_rejects_changed_postings_even_for_an_empty_result() -> Result<()> {
    let root = tempfile::tempdir()?;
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
    assert_eq!(kernel.search(&query)?.hits.len(), 1);
    let database = state.path().join("collections-1.2/default/current.sqlite3");
    let connection = rusqlite::Connection::open(database)?;
    connection.execute(
        "INSERT INTO current_fts(current_fts) VALUES('delete-all')",
        [],
    )?;
    drop(connection);
    assert!(
        kernel.search(&query).is_err(),
        "Corruption must not become a trusted missing match"
    );
    assert!(kernel.diagnose_current(None, None, 16, 1 << 20).is_err());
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
        2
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
    let root = tempfile::tempdir()?;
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
    assert!(!rebuilding.vector_status()?.enabled);
    assert!(!rebuilding.prepare_full_rebuild()?);
    rebuilding.reindex()?;
    assert!(!rebuilding.prepare_full_rebuild()?);
    assert_eq!(rebuilding.status()?.files, 1);
    assert!(!rebuilding.vectors_enabled()?);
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
    assert!(!rebuilding.vectors_enabled()?);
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
    let root = tempfile::tempdir()?;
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
fn managed_diagnostics_owner_opens_while_rollback_overlay_refuses_reads_and_writer() -> Result<()> {
    use airk_core::identity::Incarnation;
    use airk_store::{
        quota::Quota,
        service::{collection::Collection, data_scope},
    };
    for bytes in [0, 512] {
        let owner = tempfile::tempdir()?;
        let base = owner.path().canonicalize()?;
        let source = base.join("source");
        let data = base.join("data");
        let control = base.join("control");
        fs::create_dir(&source)?;
        fs::create_dir(&control)?;
        let original = b"captured immutable source\n";
        fs::write(source.join("captured.txt"), original)?;
        let _bound = data_scope::bind(&data, &control, Incarnation::from_bytes([91; 16]))?;
        let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "fixture")?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let collection =
            Collection::existing(&data, source.to_str().context("source path")?, "fixture")?;
        let store = collection.selected_store()?;
        let scope = store
            .current_scope(source.to_str().context("source path")?, "fixture")?
            .context("Current scope missing")?;
        let quota = Quota::for_store(&store)?;
        let capacity = serde_json::from_slice::<serde_json::Value>(&fs::read(
            store.directory().join("current-owner.json"),
        )?)?["capacity"]
            .as_u64()
            .context("Current capacity missing")?;
        let database = store.directory().join("current.sqlite3");
        let journal = store.directory().join("current.sqlite3-journal");
        let main_bytes = fs::read(&database)?;
        let injected = vec![0u8; bytes];
        fs::write(&journal, &injected)?;
        drop(kernel);
        let diagnostic =
            Kernel::open_service_collection_for_diagnostics(&source, Some(data), "fixture")?;
        let error = diagnostic
            .read_file("captured.txt", 1, 1, 4096)
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("rollback sidecar cannot overlay service WAL storage"),
            "{error:#}"
        );
        let writer = store.lock()?;
        let error = store
            .current_write(&writer, &quota, &scope, capacity)
            .err()
            .context("writer admitted rollback overlay")?;
        assert_eq!(
            error.to_string(),
            "rollback sidecar cannot overlay service WAL storage"
        );
        assert_eq!(fs::read(&database)?, main_bytes);
        assert_eq!(fs::read(&journal)?, injected);
        assert_eq!(fs::read(source.join("captured.txt"))?.as_slice(), original);
    }
    Ok(())
}

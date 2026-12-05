// SPDX-License-Identifier: Apache-2.0
//! Native indexing reports the stage where plain metadata was refused.
use super::*;
use std::fs;

const ORIGINAL_SOURCE: &[u8] = b"unchanged native diagnostic fixture\n";
const JSON_EOF: &str = "0: EOF while parsing an object at line 1 column 1\n";

fn fixture() -> Result<(tempfile::TempDir, Kernel, airk_store::FileStore)> {
    let fixture = tempfile::tempdir()?;
    let base = fixture.path().canonicalize()?;
    let source = base.join("source");
    let data = base.join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(source.join("memo.txt"), ORIGINAL_SOURCE)?;
    let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "fixture")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    // A vector setting exists, but no model is installed. Metadata must refuse
    // before inference admission or any publication for the new source.
    kernel.configure_vectors(true)?;
    fs::write(source.join("pending.txt"), b"unpublished source\n")?;
    let collection = airk_store::service::collection::Collection::existing(
        &data,
        source.to_str().context("fixture source is not UTF-8")?,
        "fixture",
    )?;
    let store = collection.select()?.store.clone();
    Ok((fixture, kernel, store))
}

fn index_failures(kernel: &Kernel) -> [Option<anyhow::Error>; 3] {
    let direct = kernel.index_service_sources().err();
    let [index, reconcile] = [JobKind::Index, JobKind::Reconcile].map(|kind| {
        execute(
            kernel,
            kind,
            airk_core::identity::Sha256Digest::from_bytes([7; 32]),
        )
        .err()
    });
    [direct, index, reconcile]
}

fn assert_index_failures(
    failures: [Option<anyhow::Error>; 3],
    code: &str,
    chain: &str,
) -> Result<()> {
    for failure in failures {
        let error = failure.context("corrupt metadata was accepted by an index path")?;
        assert_eq!(
            airk_kernel::diagnostics::indexing_failure_code(&error).as_deref(),
            Some(code)
        );
        let detail = airk_host::service_logs::FailureDetail::capture(&error);
        assert_eq!(detail.chain, chain);
        assert!(!detail.truncated);
    }
    Ok(())
}

#[test]
fn corrupt_plain_scope_keeps_exact_stage_across_index_paths() -> Result<()> {
    let (fixture, kernel, store) = fixture()?;
    let source = kernel.root();
    let publication = kernel.status()?.publication;
    let database = rusqlite::Connection::open_with_flags(
        store.directory().join("index.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    let scope_bytes = || {
        database.query_row("SELECT value FROM meta WHERE key='scope'", [], |row| {
            row.get::<_, Vec<u8>>(0)
        })
    };
    let original = scope_bytes()?;
    assert_eq!(
        database.execute(
            "UPDATE meta SET value=?1 WHERE key='scope'",
            [b"{".as_slice()]
        )?,
        1
    );
    let bare = store
        .current_scope(source.to_str().unwrap(), "fixture")
        .err();
    let settings = kernel.vectors_enabled().err();
    let failures = index_failures(&kernel);
    assert_eq!(
        database.execute("UPDATE meta SET value=?1 WHERE key='scope'", [&original])?,
        1
    );
    let bare = bare.context("corrupt native scope was accepted")?;
    assert_eq!(
        airk_kernel::diagnostics::indexing_failure_code(&bare).as_deref(),
        Some("metadata_incomplete")
    );
    let settings = settings.context("vector policy admitted a corrupt current scope")?;
    assert_eq!(
        airk_kernel::diagnostics::indexing_failure_code(&settings).as_deref(),
        Some("metadata_incomplete")
    );
    assert_eq!(
        airk_host::service_logs::FailureDetail::capture(&settings).chain,
        JSON_EOF
    );
    assert_index_failures(
        failures,
        "index_current_scope_metadata_incomplete",
        "0: current_scope\n1: EOF while parsing an object at line 1 column 1\n",
    )?;
    assert_eq!(scope_bytes()?, original);
    drop(database);
    assert_eq!(fs::read(source.join("memo.txt"))?, ORIGINAL_SOURCE);
    assert_eq!(kernel.status()?.publication, publication);
    kernel
        .refresh_service_snapshot()?
        .require_service_sources()?;
    let offline = fixture.path().canonicalize()?.join("offline");
    fs::rename(source, &offline)?;
    let unavailable = kernel
        .refresh_service_snapshot()
        .and_then(|selected| selected.require_service_sources());
    fs::rename(&offline, source)?;
    assert!(
        unavailable
            .err()
            .context("missing source was admitted")?
            .is::<airk_kernel::service_projects::SourceUnavailable>()
    );
    Ok(())
}

#[test]
fn corrupt_vector_settings_refuse_before_any_plain_publication() -> Result<()> {
    let (_fixture, kernel, store) = fixture()?;
    let publication = kernel.status()?.publication;
    let path = store.directory().join("vector-policy.json");
    let original = fs::read(&path)?;
    fs::write(&path, b"{")?;
    let failures = index_failures(&kernel);
    fs::write(&path, &original)?;
    assert_index_failures(
        failures,
        "index_vector_settings_metadata_incomplete",
        "0: vector_settings\n1: EOF while parsing an object at line 1 column 1\n",
    )?;
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(kernel.status()?.publication, publication);
    assert_eq!(kernel.list_files("", 2, 4096)?.paths, ["memo.txt"]);
    assert_eq!(fs::read(kernel.root().join("memo.txt"))?, ORIGINAL_SOURCE);
    Ok(())
}

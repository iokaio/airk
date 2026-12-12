// SPDX-License-Identifier: Apache-2.0
use super::current_inspection::InspectCurrent;
use airk_core::Snapshot;
use airk_kernel::Kernel;
use airk_store::{
    FileStore,
    quota::{Quota, QuotaPolicy},
};
use anyhow::Result;
use std::fs;

#[test]
fn catalogs_are_compact_sources_deduplicate_and_file_reads_are_lazy() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let text = "fn retained_source_marker() {}\n";
    fs::write(root.path().join("a.rs"), text)?;
    fs::write(root.path().join("b.rs"), text)?;
    fs::write(root.path().join("c.rs"), "fn distinct_source_marker() {}\n")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.index()?;
    let directory = data.path().join("collections-1.2/default");
    let store = FileStore::new(&directory);
    let catalog = store.current_test_catalog()?.unwrap();
    assert_eq!(catalog.snapshot.storage_format, 120);
    assert_eq!(
        catalog.snapshot.artifacts["a.rs"]
            .retained
            .as_ref()
            .unwrap()
            .object,
        catalog.snapshot.artifacts["b.rs"]
            .retained
            .as_ref()
            .unwrap()
            .object,
        "path-free payloads share identical native output"
    );
    assert!(
        catalog
            .snapshot
            .artifacts
            .values()
            .all(|a| a.chunks.is_empty() && a.facts.is_empty() && a.retained.is_some())
    );
    assert!(!directory.join("objects/sources").exists());
    let db = rusqlite::Connection::open_with_flags(
        directory.join("index.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    assert_eq!(
        db.query_row("SELECT count(*) FROM payloads", [], |row| row
            .get::<_, u32>(0))?,
        2
    );
    assert!(!serde_json::to_string(&catalog.snapshot)?.contains("retained_source_marker"));
    assert_eq!(kernel.read_file("a.rs", 1, 1, 4096)?.hits[0].text, text);
    let bounded = kernel.read_file("a.rs", 1, 1, 16)?;
    assert_eq!(bounded.hits[0].text, &text[..16]);
    assert!(bounded.truncated);
    // Damage an unrelated payload while leaving its file record intact.
    assert_eq!(
        db.execute(
            "UPDATE payloads SET body=x'00' WHERE digest=(SELECT payload FROM files WHERE path=?1)",
            ["c.rs"],
        )?,
        1
    );
    assert!(
        kernel.read_file("a.rs", 1, 1, 4096)?.hits[0]
            .text
            .contains("retained_source_marker")
    );
    assert!(kernel.read_file("c.rs", 1, 1, 4096).is_err());
    assert_eq!(kernel.list_files("", 10, 4096)?.paths.len(), 3);
    assert!(
        kernel
            .outline("a.rs", 10, 4096)?
            .facts
            .iter()
            .any(|f| f.name == "retained_source_marker")
    );
    Ok(())
}

#[test]
fn quota_failure_preserves_published_evidence_and_orphans_are_reclaimed() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("a.rs"), "fn previous_fact() {}\n")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    // This fixture exercises explicit orphan reclamation after a manual failure.
    kernel.index()?;
    let generation = kernel.status()?.generation;
    let quota = Quota::open(data.path())?;
    let orphan = data
        .path()
        .join("collections-1.2/default/objects/models")
        .join("f".repeat(64));
    fs::create_dir_all(orphan.parent().unwrap())?;
    fs::write(&orphan, b"abandoned model fixture")?;
    let before = quota.status()?;
    let mut policy = QuotaPolicy::default();
    let existing = &before.collections["default"];
    let collection_limit = existing.used_bytes + existing.reserved_bytes;
    policy
        .collections
        .insert("default".into(), collection_limit);
    quota.configure(policy)?;
    fs::write(root.path().join("a.rs"), "fn unpublished_fact() {}\n")?;
    let error = kernel.index().unwrap_err();
    assert_eq!(
        airk_kernel::diagnostics::indexing_failure_code(&error).as_deref(),
        Some("index_capture_reservation_failed")
    );
    assert_eq!(kernel.status()?.generation, generation);
    assert!(
        kernel.read_file("a.rs", 1, 1, 4096)?.hits[0]
            .text
            .contains("previous_fact")
    );
    assert!(
        kernel
            .outline("a.rs", 10, 4096)?
            .facts
            .iter()
            .any(|f| f.name == "previous_fact")
    );
    let after = quota.status()?;
    assert!(after.active_reservations >= before.active_reservations);
    assert!(after.collections["default"].used_bytes <= collection_limit);
    assert_eq!(kernel.maintain_current()?.removed_files, 1);
    assert!(!orphan.exists());
    quota.configure(QuotaPolicy::default())?;
    kernel.index()?;
    assert!(kernel.status()?.generation > generation);
    Ok(())
}

#[test]
fn obsolete_unbound_json_snapshot_is_rejected_without_source_changes() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("a.rs"), "fn migrated_fact() {}\n")?;
    let previous = Snapshot::empty(root.path().canonicalize()?.to_str().unwrap().into());
    let (legacy, _) = airk_ingest::scan(root.path(), data.path(), &previous)?;
    let directory = data.path().join("collections-1.2/default");
    fs::create_dir_all(&directory)?;
    assert!(legacy.artifacts.contains_key("a.rs"));
    let legacy_bytes = serde_json::to_vec(&legacy)?;
    let snapshot = directory.join("snapshot.json");
    fs::write(&snapshot, &legacy_bytes)?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    assert!(kernel.read_file("a.rs", 1, 1, 4096).is_err());
    assert!(!directory.join("index.sqlite3").exists());
    assert_eq!(fs::read(snapshot)?, legacy_bytes);
    assert_eq!(
        fs::read_to_string(root.path().join("a.rs"))?,
        "fn migrated_fact() {}\n"
    );
    Ok(())
}

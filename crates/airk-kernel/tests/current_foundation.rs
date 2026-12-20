// SPDX-License-Identifier: Apache-2.0
//! The current lexical reader refuses the old graph store before reading evidence.
use airk_core::{SearchQuery, identity::Incarnation};
use airk_store::{FileStore, current::CurrentScope, quota::Quota};
use anyhow::{Context, Result};
use std::sync::Arc;

#[path = "current_foundation/update.rs"]
mod current_update;

#[test]
fn current_reader_refuses_the_legacy_graph_store_without_modifying_it() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let store = FileStore::new(directory.path().join("collections-1.2/foundation"));
    std::fs::create_dir_all(store.directory())?;
    let scope = CurrentScope {
        collection: "foundation".into(),
        root: directory
            .path()
            .join("source")
            .to_string_lossy()
            .into_owned(),
        incarnation: Incarnation::from_bytes([1; 16]),
    };
    let legacy = store.directory().join("current.sqlite3");
    let owner = store.directory().join("current-owner.json");
    std::fs::write(&legacy, b"retired graph database witness")?;
    std::fs::write(&owner, b"retired owner witness")?;
    let error = store
        .current_read(&scope)
        .err()
        .context("expected old format refusal")?;
    assert!(
        error.is::<airk_store::index::IncompatibleIndex>(),
        "{error:#}"
    );
    assert!(!store.plain_index_present()?);
    assert_eq!(std::fs::read(&legacy)?, b"retired graph database witness");
    assert_eq!(std::fs::read(&owner)?, b"retired owner witness");
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! Maintenance keeps the sources and the published revision.
use anyhow::Result;
mod common;
use std::fs;

#[test]
fn maintenance_preserves_sources_and_the_published_revision() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    fs::write(root.path().join("note.txt"), "original source")?;
    service.index()?;
    let before = service.published_status()?;
    service.repair(airk_core::service_maintenance::RepairOperation::Auto);
    assert_eq!(
        service.published_status()?["publication"],
        before["publication"]
    );
    assert_eq!(
        fs::read_to_string(root.path().join("note.txt"))?,
        "original source"
    );
    Ok(())
}

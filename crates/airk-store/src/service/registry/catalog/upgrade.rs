// SPDX-License-Identifier: Apache-2.0
//! Owned registry helpers of the Genesis adapter, the native refusal evidence
//! and the registration reader. AIRK never upgrades a registry in place.
use crate::service::ProjectLease;
use anyhow::{Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

const DATABASE: &str = "service-1.4.sqlite3";
const MAX_DIRECTORY_ENTRIES: usize = 16384;
const MAX_WORKER_LOCKS: usize = 4096;

mod settlement;
pub use settlement::{
    NativeReadRefusalEntrypoint, NativeRefusalDiagnostic, NativeRefusalEntrypoints,
    NativeRefusalProvenance, NativeWriteRefusalEntrypoint, RuntimeRefusal,
};

pub mod compatibility;

mod exclusion;

pub(super) fn validate_registry_files(root: &Path) -> Result<PathBuf> {
    let path = root.join(DATABASE);
    let metadata = fs::symlink_metadata(&path)?;
    crate::managed_collection::reject_file_aliases(&path, &metadata)?;
    ensure!(
        metadata.len() > 0 && metadata.len() <= super::super::MAX_DATABASE_BYTES,
        "invalid catalog source registry size"
    );
    // This explicit owned adapter may observe committed WAL. Ordinary opens
    // continue to reject overlays. No source/collection files are opened here.
    for (suffix, maximum) in [
        ("-wal", 64 * 1024 * 1024),
        ("-shm", 1024 * 1024),
        ("-journal", 64 * 1024 * 1024),
    ] {
        let overlay = root.join(format!("{DATABASE}{suffix}"));
        match fs::symlink_metadata(&overlay) {
            Ok(metadata) => {
                crate::managed_collection::reject_file_aliases(&overlay, &metadata)?;
                ensure!(
                    metadata.len() <= maximum,
                    "registry overlay exceeds upgrade bound"
                );
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let wal = super::wal::observe(&root.join(format!("{DATABASE}-wal")))?;
    ensure!(
        wal.is_some() || !root.join(format!("{DATABASE}-shm")).try_exists()?,
        "registry shared-memory overlay has no recognized WAL"
    );
    Ok(path)
}

/// Fresh genesis has no registered projects, but still fences orphan worker
/// lock entries through the bounded native ownership census.
pub(super) fn genesis_worker_leases(root: &Path) -> Result<Vec<ProjectLease>> {
    exclusion::worker_leases(root, std::iter::empty())
}

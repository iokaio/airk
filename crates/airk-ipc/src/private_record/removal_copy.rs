// SPDX-License-Identifier: Apache-2.0
//! Retire the verified payload copy beside a completed or refused CLI removal.
use airk_core::install_record::payload_inventory::{InventoryFile, PayloadInventory};
use airk_process::directory::OpenedDirectory;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read},
    path::Path,
};

pub(crate) const PROGRAM: &str = "recovery-program";
const MAX_RECOVERY_DEPTH: usize = 32;

/// Only the scoped copy is eligible. Request and inventory evidence stay
/// beside it. Known bytes are removed independently so a Windows image still
/// in use cannot retain other files. Unknown bytes and names are preserved.
pub fn prune_removal_copy(folder: &Path, inventory: &PayloadInventory) -> Result<Vec<String>> {
    let path = folder.join(PROGRAM);
    let folder = OpenedDirectory::open(folder)?;
    crate::endpoint::require_private_directory_handle(folder.as_file())?;
    let copy = match folder.open_child(OsStr::new(PROGRAM)) {
        Ok(copy) => copy,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    crate::endpoint::require_private_directory_handle(copy.as_file())?;
    let mut preserved = Vec::new();
    for (relative, entry) in &inventory.files {
        match remove_file(&copy, relative, entry) {
            Ok(true) => {}
            Ok(false) => preserved.push(format!("{relative} changed")),
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) => {}
            Err(error) => preserved.push(format!("{relative}: {error:#}")),
        }
    }
    if let Some(unknown) = find_remaining(&copy, &path)? {
        preserved.push(format!("{} remains in {PROGRAM}", unknown.display()));
    }
    Ok(preserved)
}

fn find_remaining(root: &OpenedDirectory, path: &Path) -> Result<Option<std::path::PathBuf>> {
    // Only inspect owned directory entries, never follow links. The inventory
    // bounds deletions, and one surviving entry is enough to report leftovers.
    // Keep names in the pending roster, not one directory handle per sibling.
    // Reopen the current path from the same pinned root before inspecting it.
    let mut stack = vec![std::path::PathBuf::new()];
    let mut scanned = 0;
    while let Some(prefix) = stack.pop() {
        let directory = open_descendant(root, &prefix)
            .with_context(|| format!("{} is not an owned recovery folder", prefix.display()))?;
        let absolute = path.join(&prefix);
        ensure!(
            OpenedDirectory::open(&absolute)?.identity()? == directory.identity()?,
            "recovery folder changed while checking leftovers"
        );
        for entry in std::fs::read_dir(absolute)? {
            let entry = entry?;
            scanned += 1;
            ensure!(
                scanned <= 8192,
                "recovery folder exceeds the cleanup scan limit"
            );
            let name = entry.file_name();
            let path = prefix.join(&name);
            if !entry.file_type()?.is_dir() {
                return Ok(Some(path));
            }
            stack.push(path);
        }
    }
    Ok(None)
}

fn open_descendant(root: &OpenedDirectory, path: &Path) -> Result<OpenedDirectory> {
    ensure!(
        path.components().count() <= MAX_RECOVERY_DEPTH,
        "recovery folder exceeds the cleanup depth limit"
    );
    let mut directory = root.clone();
    for name in path {
        directory = directory.open_child(name)?;
        crate::endpoint::require_private_directory_handle(directory.as_file())?;
    }
    Ok(directory)
}

fn remove_file(root: &OpenedDirectory, relative: &str, entry: &InventoryFile) -> Result<bool> {
    ensure!(
        airk_core::install_record::payload_inventory::relative_inside(relative),
        "invalid retained payload name"
    );
    let path = Path::new(relative);
    let parent = open_descendant(
        root,
        path.parent().context("retained payload parent missing")?,
    )?;
    let name = path.file_name().context("retained payload name missing")?;
    #[cfg(windows)]
    let removed = parent.remove_file_if(name, |file, proof| {
        crate::endpoint::require_private_pending_metadata_handle(file, proof)
            .map_err(|error| io::Error::other(format!("{error:#}")))?;
        parent.require_default_stream(name, file)?;
        matches(file, entry)
    })?;
    #[cfg(unix)]
    let removed = {
        let mut file = parent.open_file(name)?;
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata()?;
        ensure!(
            metadata.uid().to_string() == crate::endpoint::current_user()?
                && metadata.nlink() == 1
                && metadata.mode() & 0o022 == 0,
            "retained package file is not owned, regular and single-linked"
        );
        if matches(&mut file, entry)? {
            parent.unlink_file(name)?;
            true
        } else {
            false
        }
    };
    Ok(removed)
}

fn matches(file: &mut File, expected: &InventoryFile) -> io::Result<bool> {
    if file.metadata()?.len() != expected.bytes {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    let count = io::copy(&mut file.take(expected.bytes.saturating_add(1)), &mut hash)?;
    let digest = airk_core::identity::Sha256Digest::from_bytes(hash.finalize().into());
    Ok(count == expected.bytes && digest == expected.sha256)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn notices_cleanup_fits_the_macos_descriptor_limit() -> Result<()> {
        const CHILD: &str = "AIRK_TEST_REMOVAL_COPY_256_FDS";
        if std::env::var_os(CHILD).is_none() {
            let result = std::process::Command::new("/bin/sh")
                .args(["-c", "ulimit -n 256 && exec \"$@\"", "airk-removal-copy-test"])
                .arg(std::env::current_exe()?)
                .args([
                    "--exact",
                    "private_record::removal_copy::tests::notices_cleanup_fits_the_macos_descriptor_limit",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()?;
            assert!(
                result.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr),
            );
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return Ok(());
        }

        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?.join(PROGRAM);
        let notices = base.join("notices");
        crate::endpoint::prepare_root(&base)?;
        crate::endpoint::prepare_root(&notices)?;
        for index in 0..429 {
            crate::endpoint::prepare_root(&notices.join(format!("dependency-{index}")))?;
        }
        let root = OpenedDirectory::open(&base)?;
        assert_eq!(find_remaining(&root, &base)?, None);
        Ok(())
    }
}

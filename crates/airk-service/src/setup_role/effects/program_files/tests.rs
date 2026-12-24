// SPDX-License-Identifier: Apache-2.0
use super::*;
use sha2::{Digest, Sha256};

fn hash(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}
fn write(folder: &std::path::Path, name: &str, bytes: &[u8]) {
    airk_ipc::private_record::write_private(folder, name, bytes, 4096, true).unwrap();
}

#[test]
fn owned_payload_removal_preserves_changed_files_and_is_idempotent() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let path = owner.path().canonicalize()?.join("program");
    airk_ipc::endpoint::prepare_root(&path)?;
    let root = OpenedDirectory::open(&path)?;
    write(&path, "payload", b"modified");
    assert_eq!(
        remove(&root, "payload", hash(b"original"), Some(8))?,
        Removal::Changed
    );
    assert_eq!(std::fs::read(path.join("payload"))?, b"modified");
    write(&path, "payload", b"original");
    assert_eq!(
        remove(&root, "payload", hash(b"original"), Some(8))?,
        Removal::Removed
    );
    assert!(!path.join("payload").exists());
    assert_eq!(
        remove(&root, "payload", hash(b"original"), Some(8))?,
        Removal::Absent
    );
    Ok(())
}

#[test]
fn owned_payload_removal_refuses_hardlink_aliases_and_traversal() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let path = owner.path().canonicalize()?.join("program");
    airk_ipc::endpoint::prepare_root(&path)?;
    write(&path, "payload", b"original");
    std::fs::hard_link(path.join("payload"), owner.path().join("source-alias"))?;
    let root = OpenedDirectory::open(&path)?;
    let outcome = remove(&root, "payload", hash(b"original"), Some(8));
    assert!(outcome.is_err() || outcome? == Removal::Changed);
    assert_eq!(
        std::fs::read(owner.path().join("source-alias"))?,
        b"original"
    );
    assert_eq!(std::fs::read(path.join("payload"))?, b"original");
    assert!(remove(&root, "../source-alias", hash(b"original"), Some(8)).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn unix_payload_removal_stays_in_original_root_and_refuses_symlinked_ancestors() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let path = owner.path().canonicalize()?;
    let program = path.join("program");
    airk_ipc::endpoint::prepare_root(&program)?;
    write(&program, "payload", b"original");
    let root = OpenedDirectory::open(&program)?;
    std::fs::rename(&program, path.join("original-program"))?;
    airk_ipc::endpoint::prepare_root(&program)?;
    write(&program, "payload", b"replacement source");
    assert_eq!(
        remove(&root, "payload", hash(b"original"), Some(8))?,
        Removal::Removed
    );
    assert_eq!(
        std::fs::read(program.join("payload"))?,
        b"replacement source"
    );
    std::os::unix::fs::symlink(&program, path.join("original-program/lib"))?;
    assert!(remove(&root, "lib/payload", hash(b"replacement source"), Some(18)).is_err());
    assert_eq!(
        std::fs::read(program.join("payload"))?,
        b"replacement source"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn unix_removal_clears_installer_mode_folders_but_preserves_writable_folders() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};

    let owner = airk_host::test_support::tempdir()?;
    let program = owner.path().canonicalize()?.join("program");
    airk_ipc::endpoint::prepare_root(&program)?;
    for (folder, mode) in [("lib", 0o755), ("foreign-writable", 0o775)] {
        let path = program.join(folder);
        fs::create_dir(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
    }
    let root = OpenedDirectory::open(&program)?;
    empty_folder(&root, "lib")?;
    assert!(!program.join("lib").exists());
    assert!(empty_folder(&root, "foreign-writable").is_err());
    assert!(program.join("foreign-writable").is_dir());
    Ok(())
}

#[cfg(windows)]
#[test]
fn owned_payload_with_foreign_alternate_stream_is_preserved() -> Result<()> {
    let temporary = airk_host::test_support::tempdir()?;
    let path = temporary.path().join("program");
    airk_ipc::endpoint::prepare_root(&path)?;
    write(&path, "payload", b"original");
    std::fs::write(path.join("payload:foreign"), b"preserve foreign stream")?;
    let root = OpenedDirectory::open(&path)?;
    assert!(remove(&root, "payload", hash(b"original"), Some(8)).is_err());
    assert_eq!(
        std::fs::read(path.join("payload:foreign"))?,
        b"preserve foreign stream"
    );
    assert_eq!(std::fs::read(path.join("payload"))?, b"original");
    Ok(())
}

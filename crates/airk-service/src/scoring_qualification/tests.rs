// SPDX-License-Identifier: Apache-2.0

use super::image::HeldFile;
use airk_core::workbench_scoring::{FilePin, raw_digest};
use airk_process::directory::OpenedDirectory;
use anyhow::Result;
use std::path::Path;

#[test]
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn running_image_rejects_another_file_with_identical_bytes() -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::fs::File;

    let current = std::env::current_exe()?;
    let root = OpenedDirectory::open(current.parent().unwrap())?;
    let name = Path::new(current.file_name().unwrap());
    let mut image = HeldFile::open(&root, name, true)?;
    let mut expected_bytes = File::open(&current)?;
    let mut digest = Sha256::new();
    let bytes = std::io::copy(&mut expected_bytes, &mut digest)?;
    let expected = FilePin {
        bytes,
        sha256: airk_core::identity::Sha256Digest::from_bytes(digest.finalize().into()),
    };
    image.authenticate(&expected, true)?;
    image.recheck(&root, name, true)?;

    let fixture = tempfile::tempdir()?;
    let name = Path::new("other-image");
    std::fs::copy(&current, fixture.path().join(name))?;
    let root = OpenedDirectory::open(fixture.path())?;
    let mut other = HeldFile::open(&root, name, true)?;
    other.authenticate(&expected, false)?;
    assert!(other.authenticate(&expected, true).is_err());
    Ok(())
}

#[test]
fn native_image_requires_rooted_name_and_exact_digest() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let name = Path::new("service-image");
    std::fs::write(fixture.path().join(name), b"native bytes")?;
    let root = OpenedDirectory::open(fixture.path())?;
    assert!(HeldFile::open(&root, Path::new("sub/../service-image"), true).is_err());
    let mut image = HeldFile::open(&root, name, true)?;
    assert!(
        image
            .authenticate(
                &FilePin {
                    bytes: 12,
                    sha256: raw_digest(b"forged bytes")
                },
                false
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn scoring_file_matches_the_pinned_bytes_and_refuses_length_or_digest_changes() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let name = Path::new("model.onnx");
    let path = fixture.path().join(name);
    std::fs::write(&path, b"pinned")?;
    let root = OpenedDirectory::open(fixture.path())?;
    let pin = FilePin {
        bytes: 6,
        sha256: raw_digest(b"pinned"),
    };
    HeldFile::open(&root, name, false)?.authenticate(&pin, false)?;

    for altered in [b"short".as_slice(), b"edited"] {
        std::fs::write(&path, altered)?;
        assert!(
            HeldFile::open(&root, name, false)?
                .authenticate(&pin, false)
                .is_err()
        );
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn held_windows_image_denies_ordinary_write_and_delete_opens() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let name = Path::new("service-image");
    let path = fixture.path().join(name);
    std::fs::write(&path, b"native bytes")?;
    let root = OpenedDirectory::open(fixture.path())?;
    let image = HeldFile::open(&root, name, true)?;
    let denied = std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap_err();
    assert_eq!(denied.raw_os_error(), Some(32));
    let denied = std::fs::remove_file(&path).unwrap_err();
    assert_eq!(denied.raw_os_error(), Some(32));
    image.recheck(&root, name, true)?;
    Ok(())
}

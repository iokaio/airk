// SPDX-License-Identifier: Apache-2.0

use super::*;
use airk_core::workbench_scoring::{FilePin, raw_digest};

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

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "requires the reviewed release pair and downloaded production proof"]
fn verify_downloaded_windows_qualification() -> Result<()> {
    use std::{env, fs};

    fn input(key: &str) -> Result<PathBuf> {
        env::var_os(key)
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("missing {key}"))
    }

    let runtime = input("AIRK_SCORING_VERIFY_RUNTIME")?;
    let binding: PackageBinding =
        serde_json::from_slice(&fs::read(input("AIRK_SCORING_VERIFY_BINDING")?)?)?;
    let catalog = fs::read(input("AIRK_SCORING_VERIFY_CATALOG")?)?;
    verify_staged(Package {
        runtime: &runtime,
        service: Path::new("airksvc.exe"),
        client: Path::new("airk.exe"),
        catalog: &catalog,
        binding: &binding,
    })?;
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn verified_fit_needs_the_running_image_and_fixed_trust() -> Result<()> {
    use std::fs;

    let fixture: serde_json::Value = serde_json::from_str(include_str!("fixtures/resident.json"))?;
    let catalog = Catalog::decode(&serde_json::to_vec(&fixture["catalog"])?)?;
    let catalog_bytes = serde_json::to_vec(&catalog)?;
    let proof = Qualification::decode(&serde_json::to_vec(&fixture["proof"])?)?;
    let proof_bytes = serde_json::to_vec(&proof)?;
    let directory = tempfile::tempdir()?;
    fs::create_dir(directory.path().join("proofs"))?;
    fs::write(
        directory.path().join("service"),
        b"synthetic signed service",
    )?;
    fs::write(directory.path().join("client"), b"synthetic signed client")?;
    fs::write(directory.path().join(PROOF), &proof_bytes)?;
    let signed = serde_json::to_vec(&fixture[bundle::resident_fixture_branch()])?;
    fs::write(directory.path().join(BUNDLE), signed)?;
    let package = || Package {
        runtime: directory.path(),
        service: Path::new("service"),
        client: Path::new("client"),
        catalog: &catalog_bytes,
        binding: &proof.binding,
    };
    let test_auth = |bytes: &[u8], signed: &[u8], expected: &PackageBinding| {
        bundle::authenticate_resident_fixture(bytes, signed, expected, &fixture)
    };
    assert!(
        verify_installed(package()).is_err(),
        "production trust refuses the synthetic signer"
    );
    let error = verify(package(), true, test_auth)
        .err()
        .expect("fictional image must not map");
    assert!(
        error.to_string().contains("Windows image mapping"),
        "{error:#}"
    );

    let fitted = &catalog.profiles[0].fit;
    let mut staged = verify(package(), false, test_auth)?;
    assert!(staged.offer_for(fitted).is_err());
    // The earlier assertion covers the real running-image fence. Exercise
    // exact offer matching separately against this cryptographically verified roster.
    staged.running = true;
    assert_eq!(staged.offer_for(fitted)?, Some(&catalog.profiles[0]));
    let mut wrong = fitted.clone();
    wrong.driver = "another-driver".into();
    assert!(staged.offer_for(&wrong)?.is_none());
    wrong = fitted.clone();
    wrong.device_id = "another-device".into();
    assert!(staged.offer_for(&wrong)?.is_none());
    wrong = fitted.clone();
    wrong.unified = true;
    assert!(staged.offer_for(&wrong)?.is_none());
    wrong = fitted.clone();
    wrong.vendor = airk_core::workbench_scoring::Vendor::Intel;
    assert!(staged.offer_for(&wrong)?.is_none());
    drop(staged);

    let mut noncanonical = proof_bytes;
    noncanonical.push(b'\n');
    fs::write(directory.path().join(PROOF), &noncanonical)?;
    let authentic_noncanonical = |_: &[u8], _: &[u8], _: &PackageBinding| Ok(());
    let error = verify(package(), false, authentic_noncanonical)
        .err()
        .expect("canonical proof required");
    assert!(error.to_string().contains("canonical"), "{error:#}");
    Ok(())
}

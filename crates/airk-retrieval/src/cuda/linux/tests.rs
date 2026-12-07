// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::time::Duration;

#[test]
fn current_static_image_handle_matches_kernel_executable() -> Result<()> {
    let main = Handle::main_image()?;
    let expected = ImageId::file(&File::open("/proc/self/exe")?)?;
    assert_eq!(main.id()?, expected);
    assert!(mappings::executable_paths()?.contains_key(&expected));
    Ok(())
}

#[test]
fn no_load_resolves_exact_resident_libc_and_refuses_other_symbol_owner() -> Result<()> {
    let libc = Handle::no_load("libc.so.6")?.context("GNU/Linux libc not resident")?;
    let canonical = Held::system_path("libc.so.6")?;
    let file = File::open(canonical)?;
    let actual = ImageId::file(&file)?;
    assert_eq!(libc.id()?, actual);
    let wrong = ImageId::file(&File::open("/proc/self/exe")?)?;
    type GetPid = unsafe extern "C" fn() -> i32;
    assert!(unsafe { libc.symbol::<GetPid>(c"getpid", wrong) }.is_err());
    let function = unsafe { libc.symbol::<GetPid>(c"getpid", actual) }?;
    assert_eq!(unsafe { function() } as u32, std::process::id());
    assert!(Handle::no_load("airk-absent-no-load-control.so")?.is_none());
    Ok(())
}

#[test]
fn pinned_host_elf_metadata_uses_real_loaded_libc_image() -> Result<()> {
    let path = Held::system_path("libc.so.6")?;
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let dynamic =
        super::super::elf::inspect(&mut file, len, Instant::now() + Duration::from_secs(2))?;
    assert_eq!(dynamic.soname.as_deref(), Some("libc.so.6"));
    assert!(dynamic.needed.contains(&"ld-linux-x86-64.so.2".to_owned()));
    Ok(())
}

#[test]
fn private_image_is_write_sealed_before_read_execute_mapping() -> Result<()> {
    use std::io::{Read, Seek, Write};
    use std::os::fd::AsRawFd;
    let mut file = held::private_image()?;
    let data = b"AIRK native loader seal control";
    file.write_all(data)?;
    held::seal_image(&file)?;
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GET_SEALS) };
    let required = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
    assert!(flags >= 0);
    assert_eq!(flags & required, required);
    assert!(file.set_len(0).is_err());
    assert!(file.set_len(512).is_err());
    file.rewind()?;
    assert!(file.write_all(b"X").is_err());
    let mut actual = Vec::new();
    file.read_to_end(&mut actual)?;
    assert_eq!(actual, data);
    // Query actual kernel mapping permission. No bytes in the mapping are executed.
    let address = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            data.len(),
            libc::PROT_READ | libc::PROT_EXEC,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        )
    };
    ensure!(
        address != libc::MAP_FAILED,
        "sealed CUDA image could not be mapped read/execute"
    );
    let seen = mappings::identity_at(address as usize);
    let status = unsafe { libc::munmap(address, data.len()) };
    assert_eq!(status, 0);
    assert_eq!(seen?, ImageId::file(&file)?);
    Ok(())
}

#[test]
fn workbench_cuda_rejects_linux_loader_interposition() {
    for name in ["LD_PRELOAD", "LD_LIBRARY_PATH", "LD_AUDIT", "LD_DEBUG"] {
        let error = protected_environment([name.into()].into_iter()).unwrap_err();
        assert!(error.is::<UntrustedLibraryLocation>());
    }
    assert!(protected_environment(["PATH".into()].into_iter()).is_ok());
}

#[test]
fn workbench_cuda_refuses_an_absent_linux_provider_before_loading() -> Result<()> {
    let root = tempfile::tempdir_in(airk_process::user_folders::home()?)?;
    let provider = manifest::linux::ElfFile {
        name: "libonnxruntime_providers_cuda.so".into(),
        bytes: 1,
        sha256: Sha256Digest::from_bytes([1; 32]),
        soname: Some("libonnxruntime_providers_cuda.so".into()),
        needed: Vec::new(),
    };
    let outcome = hold_workbench_asset(
        root.path(),
        &provider,
        Instant::now() + std::time::Duration::from_secs(2),
    );
    let Err(error) = outcome else {
        anyhow::bail!("absent provider unexpectedly opened");
    };
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(std::io::ErrorKind::NotFound)
    );
    Ok(())
}

#[test]
fn host_libraries_are_admitted_by_trusted_root_and_soname() -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let path = Held::system_path("libc.so.6")?;
    let (held, row) = Held::host(&path, "libc.so.6", deadline)?;
    assert_eq!(row.soname.as_deref(), Some("libc.so.6"));
    assert!(row.needed.contains(&"ld-linux-x86-64.so.2".to_owned()));
    assert_ne!(held.sha, Sha256Digest::from_bytes([0; 32]));
    // The same root-owned image under another admitted name is a mismatch.
    let Err(error) = Held::host(&path, "libm.so.6", deadline) else {
        anyhow::bail!("libc admitted as libm");
    };
    assert!(error.is::<PrerequisiteMismatch>());
    Ok(())
}

#[test]
fn host_roots_follow_payload_imports_and_always_include_the_driver() -> Result<()> {
    let mut value = manifest::linux::scientific_test_manifest();
    value["closure"]["system_imports"] =
        serde_json::json!(["libc.so.6", "libcuda.so.1", "libstdc++.so.6", "libz.so.1"]);
    value["closure"]["files"][1]["needed"] =
        serde_json::json!(["libonnxruntime_providers_shared.so", "libstdc++.so.6"]);
    let descriptor = manifest::linux::Descriptor::parse(&serde_json::to_vec(&value)?)?;
    let roots = host_roots(&descriptor);
    assert_eq!(
        roots,
        BTreeSet::from(["libcuda.so.1".to_owned(), "libstdc++.so.6".to_owned()])
    );
    Ok(())
}
#[test]
fn absent_cuda_prerequisite_is_typed_missing_not_untrusted() {
    // Decision 76: CUDA and cuDNN are user-installed. An absent library must
    // report prerequisite_missing so status can tell the user what to install.
    let error = Held::vendor_path("libcudnn_airk_absent_control.so.9").unwrap_err();
    assert!(error.is::<PrerequisiteMissing>(), "{error:#}");
    assert!(!error.is::<UntrustedLibraryLocation>());
    let error = Held::system_path("libairk-absent-host-control.so.1").unwrap_err();
    assert!(error.is::<PrerequisiteMissing>(), "{error:#}");
}
#[test]
fn wsl_graphics_libraries_with_origin_runpath_are_refused() -> Result<()> {
    // WSL ships libd3d12.so with RUNPATH $ORIGIN. The loader never admits a host
    // image that can redirect its own search path; on other hosts it is absent.
    let path = std::path::Path::new("/usr/lib/wsl/lib/libd3d12.so");
    if !path.exists() {
        return Ok(());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let Err(error) = Held::host(path, "libd3d12.so", deadline) else {
        anyhow::bail!("an $ORIGIN host library was admitted");
    };
    // The ELF owner refuses the unsealed $ORIGIN search path before the
    // host-specific UntrustedLibraryLocation check can run.
    assert!(format!("{error:#}").contains("search path"), "{error:#}");
    Ok(())
}
#[test]
fn mapping_paths_name_the_running_executable() -> Result<()> {
    let image = ImageId::file(&File::open("/proc/self/exe")?)?;
    let paths = mappings::executable_paths()?;
    assert_eq!(
        paths.get(&image).cloned().flatten(),
        Some(std::fs::canonicalize("/proc/self/exe")?)
    );
    Ok(())
}

#[test]
fn driver_companions_need_an_nvidia_name_driver_location_and_exact_identity() -> Result<()> {
    // libc is root-owned in a driver location but is not a driver companion.
    let libc = Held::system_path("libc.so.6")?;
    let libc_id = ImageId::file(&File::open(&libc)?)?;
    assert!(!driver_companion(&libc, libc_id));
    // A user-owned file with a companion name is never admitted.
    let root = tempfile::tempdir_in(airk_process::user_folders::home()?)?;
    let fake = root.path().join("libnvidia-ptxjitcompiler.so.1");
    std::fs::write(&fake, b"not a driver")?;
    assert!(!driver_companion(
        &fake,
        ImageId::file(&File::open(&fake)?)?
    ));
    // On WSL, the real driver-store libcuda is admitted only with its own identity.
    let store = std::path::Path::new("/usr/lib/wsl/drivers");
    if let Some(driver) = std::fs::read_dir(store)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .find_map(|entry| {
            let candidate = entry.path().join("libcuda.so.1.1");
            candidate.exists().then_some(candidate)
        })
    {
        let id = ImageId::file(&File::open(&driver)?)?;
        assert!(driver_companion(&driver, id));
        assert!(!driver_companion(&driver, libc_id));
    }
    Ok(())
}
#[test]
fn image_identity_matches_the_kernel_mapping_view_on_overlay_mounts() -> Result<()> {
    // WSL mounts /usr/lib/wsl/lib as overlayfs; fstat and /proc/self/maps then
    // disagree on the device. The identity must equal what a mapping reports.
    for path in [
        "/usr/lib/wsl/lib/libcuda.so.1",
        "/usr/lib/x86_64-linux-gnu/libc.so.6",
    ] {
        let path = std::path::Path::new(path);
        if !path.exists() {
            continue;
        }
        let file = File::open(path)?;
        let identity = ImageId::file(&file)?;
        let canonical = std::fs::canonicalize(path)?;
        let mapped = mappings::executable_paths()?
            .into_iter()
            .find(|(_, mapped)| mapped.as_deref() == Some(canonical.as_path()))
            .map(|(image, _)| image);
        if let Some(mapped) = mapped {
            assert_eq!(identity, mapped, "{}", path.display());
        }
    }
    Ok(())
}
#[test]
fn protected_vendor_maps_the_held_original_not_a_copy() -> Result<()> {
    // libc stands in for an NVIDIA library: root-owned, in a protected root.
    let deadline = Instant::now() + Duration::from_secs(5);
    let path = Held::system_path("libc.so.6")?;
    let (_, observed) = Held::host(&path, "libc.so.6", deadline)?;
    let held = Held::protected_vendor(&path, &observed, deadline)?;
    assert_eq!(
        ImageId::file(held.image_file())?,
        ImageId::file(&File::open(&path)?)?
    );
    Ok(())
}

#[test]
fn held_image_replaced_after_hashing_is_refused() -> Result<()> {
    let root = tempfile::tempdir_in(airk_process::user_folders::home()?)?;
    let path = root.path().join("held-control.bin");
    std::fs::write(&path, b"original bytes")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut held = Held::open(&path, false, 1 << 20)?;
    held.metadata_bytes(deadline)?;
    held.recheck(deadline)?;
    // Replacing the path with a new inode is refused.
    let replacement = root.path().join("replacement.bin");
    std::fs::write(&replacement, b"original bytes")?;
    std::fs::rename(&replacement, &path)?;
    assert!(held.recheck(deadline).is_err());
    // Changing the held inode's bytes in place is refused too.
    let mut held = Held::open(&path, false, 1 << 20)?;
    held.metadata_bytes(deadline)?;
    // The size is part of the stamp, so no clock granularity is involved.
    std::io::Write::write_all(
        &mut std::fs::OpenOptions::new().append(true).open(&path)?,
        b"!",
    )?;
    assert!(held.recheck(deadline).is_err());
    Ok(())
}

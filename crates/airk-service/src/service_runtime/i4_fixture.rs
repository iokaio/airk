// SPDX-License-Identifier: Apache-2.0
//! Admission for a disposable Windows I4 record in a test-feature debug image.
use airk_core::install_record::{
    InstallPointer, InstallRecord, Installer, Locations, MAX_POINTER_BYTES, MAX_RECORD_BYTES,
    RECORD_FILE, Signing,
};
use airk_ipc::endpoint::{
    require_existing_root, require_owner_private, require_private_metadata_handle,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{File, OpenOptions},
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

const AIRK: &str = "service/airk.exe";
const AIRKCTL: &str = "bin/airkctl.exe";

pub(super) fn admit(root: &Path, control: &Path) -> Result<[File; 2]> {
    let (files, locations) = airk_process::user_folders::select_i4_fixture_root(root, |root| {
        validate_installation(root, control)
    })?;
    ensure!(
        airk_host::service_locations::adopt_for_control(control, Some(locations))?,
        "I4 fixture log root could not be adopted"
    );
    Ok(files)
}

fn validate_installation(root: &Path, control: &Path) -> Result<([File; 2], Locations)> {
    require_existing_root(root)?;
    let pointer_folder = root.join("install-pointer");
    let program = root.join("program");
    let state = root.join("state");
    for path in [
        pointer_folder.clone(),
        program.clone(),
        program.join("service"),
        program.join("bin"),
        state.clone(),
        root.join("data"),
        root.join("cache"),
        root.join("logs"),
    ] {
        require_existing_root(&path)?;
    }
    require_existing_root(control)?;
    ensure!(
        control.canonicalize()? == state.canonicalize()?,
        "I4 fixture control is outside the installation"
    );
    let (pointer_file, pointer_bytes) =
        pin_metadata(&pointer_folder.join("current.json"), MAX_POINTER_BYTES)?;
    let pointer = InstallPointer::decode(&pointer_bytes)
        .map_err(|error| anyhow::anyhow!("I4 fixture pointer: {}", error.code()))?;
    ensure!(
        Path::new(&pointer.program) == program,
        "I4 fixture pointer has another program directory"
    );
    let (record_file, record_bytes) = pin_metadata(&program.join(RECORD_FILE), MAX_RECORD_BYTES)?;
    let record = InstallRecord::decode(&record_bytes, &pointer)
        .map_err(|error| anyhow::anyhow!("I4 fixture record: {}", error.code()))?;
    let Locations {
        program: recorded_program,
        data,
        state: recorded_state,
        cache,
        logs,
    } = &record.locations;
    ensure!(
        Path::new(recorded_program) == program
            && Path::new(data) == root.join("data")
            && Path::new(recorded_state) == state
            && Path::new(cache) == root.join("cache")
            && Path::new(logs) == root.join("logs")
            && record.installed_by.installer == Installer::Portable
            && record.executables.airk.path == AIRK
            && record.executables.airkctl.path == AIRKCTL,
        "I4 fixture record escapes its disposable layout"
    );
    let airk = program.join(AIRK);
    let airkctl = program.join(AIRKCTL);
    ensure!(
        std::env::current_exe()?.canonicalize()? == airk.canonicalize()?,
        "I4 fixture must launch its own service image"
    );
    verify_images(root, &record.signing, &[&airkctl, &airk])?;
    Ok(([pointer_file, record_file], record.locations))
}

// Hold read handles with no write/delete sharing across the service lifetime.
// Both production discovery readers see the same validated fixture bytes.
fn pin_metadata(path: &Path, limit: usize) -> Result<(File, Vec<u8>)> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    require_private_metadata_handle(&file)?;
    let mut bytes = Vec::new();
    (&mut file).take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= limit,
        "I4 fixture metadata exceeds its byte limit"
    );
    Ok((file, bytes))
}

pub(super) fn verify_images(root: &Path, signing: &Signing, images: &[&Path]) -> Result<()> {
    let program: PathBuf = root.join("program");
    ensure!(
        images
            == [
                program.join(AIRKCTL).as_path(),
                program.join(AIRK).as_path()
            ]
            && matches!(signing, Signing::Windows { publisher, identity_eku }
                if publisher == "AIRK disposable I4 fixture" && identity_eku == "0.0"),
        "I4 fixture recording refuses images outside the admitted test layout"
    );
    for image in images {
        let metadata = std::fs::symlink_metadata(image)?;
        ensure!(
            metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "I4 fixture image is redirected"
        );
        require_owner_private(image).context("I4 fixture image owner differs")?;
    }
    Ok(())
}

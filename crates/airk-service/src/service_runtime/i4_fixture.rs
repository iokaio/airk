// SPDX-License-Identifier: Apache-2.0
//! Admission for a disposable Windows I4 record in a test-feature debug image.
use airk_core::install_record::{
    InstallPointer, InstallRecord, Installer, Locations, MAX_POINTER_BYTES, MAX_RECORD_BYTES,
    PORTABLE_RUNTIME_DIR, RECORD_FILE, WINDOWS_PORTABLE_EXECUTABLES,
};
use airk_ipc::endpoint::{require_existing_root, require_private_metadata_handle};
use airk_process::directory::OpenedDirectory;
use anyhow::{Result, ensure};
use std::{
    fs::{File, OpenOptions},
    io::Read,
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

pub(super) fn admit(root: &Path, control: &Path) -> Result<[File; 2]> {
    let (files, locations) = airk_process::user_folders::select_i4_fixture_root(root, |root| {
        validate_installation(root, control)
    })?;
    let selected = airk_process::user_folders::i4_fixture_root().expect("selected I4 root");
    ensure!(
        airk_process::user_folders::install_pointer()?
            == selected.join("install-pointer/current.json"),
        "I4 fixture cannot use the real-profile install pointer"
    );
    ensure!(
        airk_host::service_locations::adopt_for_control(control, Some(locations))?,
        "I4 fixture log root could not be adopted"
    );
    Ok(files)
}

pub(super) fn admit_runtime(root: &Path, control: &Path) -> Result<()> {
    use airk_process::user_folders::{
        checked_runtime_fixture_root, install_pointer, select_i4_fixture_root,
    };

    let root = checked_runtime_fixture_root(root, control)?;
    select_i4_fixture_root(&root, |root| {
        require_existing_root(root)?;
        require_existing_root(control)?;
        require_existing_root(&root.join("install-pointer"))?;
        Ok(())
    })?;
    let pointer = install_pointer()?;
    ensure!(
        pointer == root.join("install-pointer/current.json"),
        "runtime fixture cannot use the real-profile install pointer"
    );
    let observation = serde_json::to_vec(&serde_json::json!({
        "class": "disposable_runtime",
        "pointer": pointer,
        "control": control.canonicalize()?,
    }))?;
    airk_ipc::private_record::write_private(
        &root,
        "runtime-fixture-pointer.json",
        &observation,
        16 * 1024,
        true,
    )?;
    Ok(())
}

fn validate_installation(root: &Path, control: &Path) -> Result<([File; 2], Locations)> {
    require_existing_root(root)?;
    let pointer_folder = root.join("install-pointer");
    let program = root.join("program");
    let state = root.join("state");
    let runtime = program.join(PORTABLE_RUNTIME_DIR);
    for path in [
        pointer_folder.clone(),
        program.clone(),
        runtime.clone(),
        state.clone(),
        root.join("data"),
        root.join("cache"),
        root.join("logs"),
    ] {
        require_existing_root(&path)?;
    }
    let _runtime = OpenedDirectory::open(&runtime)?;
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
    let (service_image, client_image) = WINDOWS_PORTABLE_EXECUTABLES;
    ensure!(
        Path::new(recorded_program) == program
            && Path::new(data) == root.join("data")
            && Path::new(recorded_state) == state
            && Path::new(cache) == root.join("cache")
            && Path::new(logs) == root.join("logs")
            && record.installed_by.installer == Installer::Portable
            && record.executables.airk.path == service_image
            && record.executables.airkctl.path == client_image,
        "I4 fixture record escapes its disposable layout"
    );
    let airk = program.join(service_image);
    let airkctl = program.join(client_image);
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

pub(super) use airk_ipc::install_reader::verify_i4_fixture_images as verify_images;

// SPDX-License-Identifier: Apache-2.0
//! One finalized Inno EXE/DAT custody owner for pending start and outer recheck.
use super::*;
#[cfg(windows)]
use airk_core::install_record::inno_handoff::{
    HANDOFF_FILE, HANDOFF_SCHEMA, InnoHandoff, MAX_HANDOFF_BYTES, ORIGINAL_OPERATION,
    is_uninstaller_name,
};
use airk_core::install_record::setup_recovery::InstallationImage;

#[cfg(windows)]
use {
    airk_core::install_record::setup_recovery::active::Target,
    airk_ipc::private_record,
    airk_process::directory::OpenedDirectory,
    std::{ffi::OsStr, io},
};

#[cfg(windows)]
fn retired_image(owner: &transaction::Owner) -> Result<&InstallationImage> {
    match &owner.active.target {
        Target::Remove { installation } => Ok(installation),
        _ => bail!("inno_retirement_refused: the settled owner is not a removal"),
    }
}

#[cfg(windows)]
fn retired_handoff(root: &OpenedDirectory, image: &InstallationImage) -> Result<Option<Vec<u8>>> {
    let Some(raw) = private_record::read_private_at(root, HANDOFF_FILE, MAX_HANDOFF_BYTES)? else {
        return Ok(None);
    };
    let handoff = InnoHandoff::decode(&raw, image)
        .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
    ensure!(
        canonical(&handoff) == raw,
        "inno_custody_unverified: noncanonical handoff"
    );
    let held = root.open_file(OsStr::new(HANDOFF_FILE))?;
    root.require_default_stream(OsStr::new(HANDOFF_FILE), &held)?;
    Ok(Some(raw))
}

#[cfg(windows)]
fn inventory_folders(inventory: &PayloadInventory) -> Vec<String> {
    plan::program_folders(&inventory.files.keys().cloned().collect::<Vec<_>>())
}

/// The original private directory may be reused only when all entries are
/// covered. The receipt links the handoff's installing operation to removal.
#[cfg(windows)]
pub(super) fn reusable_program(
    owner: &transaction::Owner,
    inventory: &PayloadInventory,
    cleanup: bool,
) -> Result<bool> {
    let Some(root) = owner.pinned_root("program")? else {
        return Ok(true);
    };
    let program = Path::new(&owner.active.operation.locations.program);
    let (files, folders) = files::list_program(program)?;
    let allowed = inventory_folders(inventory);
    if files.iter().any(|name| name != HANDOFF_FILE)
        || folders.iter().any(|name| !allowed.contains(name))
    {
        return Ok(false);
    }
    let handoff = if files.is_empty() {
        None
    } else {
        let handoff = retired_handoff(&root, retired_image(owner)?)?;
        ensure!(handoff.is_some(), "retired handoff changed during review");
        handoff
    };
    if cleanup {
        if let Some(raw) = handoff {
            let result = effects::program_files::remove(
                &root,
                HANDOFF_FILE,
                files::digest_bytes(&raw),
                Some(raw.len() as u64),
            )?;
            ensure!(
                result != effects::program_files::Removal::Changed,
                "handoff changed"
            );
        }
        for folder in folders {
            effects::program_files::empty_folder(&root, &folder)?;
        }
        return files::absent_or_empty(program);
    }
    Ok(true)
}

/// Inno calls this after disposing of its tracked files. The original
/// removal and image still own any handoff or program directories that remain.
pub(super) fn finish_removal(request: &SetupRequest) -> Result<()> {
    #[cfg(windows)]
    {
        let raw = files::read_operation(&request.operation)?;
        let operation: SetupOperation = serde_json::from_slice(&raw)?;
        let pointer = files::pointer_path()?;
        let _lock = files::lock()?;
        let mut owner =
            transaction::Owner::settled_inno_removal(&pointer, &operation.locations.program)?
                .context("inno_retirement_refused: settled original uninstall is missing")?;
        ensure!(
            raw == canonical(&operation) && operation == owner.active.operation,
            "inno_retirement_refused: original operation differs"
        );
        let mut receipt = owner.settled_receipt(&pointer)?;
        let image = retired_image(&owner)?;
        let inventory_digest = operation.payload_inventory_sha256;
        let folder = request
            .operation
            .parent()
            .context("operation folder missing")?;
        let inventory = files::read_inventory(&folder.join(INVENTORY_FILE), inventory_digest)?;
        let (own_path, own_digest) = own_image()?;
        authorize_image(
            &operation,
            &inventory,
            Some(&Installed {
                pointer: image.pointer.clone(),
                record: image.record.clone(),
            }),
            SetupMode::Complete,
            &own_path,
            own_digest,
            true,
        )?;
        let program = Path::new(&operation.locations.program);
        let receipt_path = files_receipt_path(
            Path::new(&operation.locations.state),
            operation.operation_id,
        );
        receipt.leftovers.retain(|item| {
            !item
                .reason
                .starts_with("settled program cleanup preserved this item: ")
        });
        let mut leave = |item: PathBuf, error: anyhow::Error| {
            predecessor_roster::retain_bounded(
                &mut receipt.leftovers,
                Leftover {
                    item: item.display().to_string(),
                    reason: format!("settled program cleanup preserved this item: {error:#}"),
                    restarts_old_service: false,
                },
                Path::new(&receipt_path),
            );
        };
        if let Some(root) = owner.pinned_root("program")? {
            if let Err(error) = retired_handoff(&root, image).and_then(|raw| {
                if let Some(raw) = raw {
                    let result = effects::program_files::remove(
                        &root,
                        HANDOFF_FILE,
                        files::digest_bytes(&raw),
                        Some(raw.len() as u64),
                    )?;
                    ensure!(
                        result != effects::program_files::Removal::Changed,
                        "handoff changed"
                    );
                }
                Ok(())
            }) {
                leave(program.join(HANDOFF_FILE), error);
            }
            // Only a completed original inventory authorizes its support directories.
            if airk_ipc::install_reader::completed_inventory(&pointer, image)?
                == Some(inventory_digest)
            {
                for directory in inventory_folders(&inventory) {
                    if let Err(error) = effects::program_files::empty_folder(&root, &directory)
                        && !error
                            .downcast_ref::<io::Error>()
                            .is_some_and(|err| err.kind() == io::ErrorKind::NotFound)
                    {
                        leave(plan::program_file(program, &directory), error);
                    }
                }
            }
            drop(root);
            if let Err(error) = owner.remove_program_root(program) {
                leave(program.to_owned(), error);
            }
        }
        let state = owner
            .pinned_root("state")?
            .context("retired setup state missing")?;
        files::write_receipt(&state, &receipt)?;
        leftovers::publish(folder, &receipt.leftovers, Path::new(&receipt_path))
    }
    #[cfg(not(windows))]
    {
        let _ = request;
        bail!("inno_retirement_unsupported: Inno removal is Windows-only")
    }
}

pub(super) fn seal(request: &SetupRequest) -> Result<()> {
    #[cfg(windows)]
    {
        let raw = files::read_operation(&request.operation)?;
        let preview: SetupOperation = serde_json::from_slice(&raw)?;
        let pointer = files::pointer_path()?;
        let _lock = files::lock()?;
        let at = transaction::admission_time(&pointer, &preview, files::digest_bytes(&raw))?
            .context("inno_seal_refused: original active owner missing")?;
        let operation = SetupOperation::decode(&raw, at)
            .map_err(|error| anyhow::anyhow!("inno_seal_refused: {}", error.code()))?;
        ensure!(
            operation.requested_by == "inno",
            "inno_seal_refused: wrong installer source"
        );
        let completed = transaction::completed_for(&pointer, &operation)?;
        let airk_core::install_record::setup_recovery::active::Target::Place { publication } =
            completed.target
        else {
            bail!("inno_seal_refused: not placing")
        };
        let installed = files::read_installation()?
            .context("inno_seal_refused: current installation missing")?;
        let image = InstallationImage {
            pointer: installed.pointer,
            record: installed.record,
        };
        ensure!(
            image == publication.candidate,
            "inno_seal_refused: current I4 changed"
        );
        verify_existing(&pointer)?;
        write(&operation, &image)?;
        println!(
            "{}",
            json!({"schema":"airk-inno-handoff-result/1","operation_id":operation.operation_id,"handoff":Path::new(&image.record.locations.program).join(HANDOFF_FILE)})
        );
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = request;
        bail!("inno_seal_unsupported: Inno custody is Windows-only")
    }
}

pub(super) fn seal_published(setup: &mut Setup) -> Result<()> {
    if setup.operation.requested_by != "inno" {
        return Ok(());
    }
    #[cfg(windows)]
    {
        setup.verify_payload()?;
        seal_owner_with(
            setup.owner.as_mut().context("published owner missing")?,
            &setup.operation,
            &files::pointer_path()?,
            write,
        )
    }
    #[cfg(not(windows))]
    {
        bail!("inno_seal_unsupported: Inno source requires Windows")
    }
}

/// Called only after the payload verification gate; the injected writer seam
/// keeps actual root/I4/original-operation reconciliation independently testable.
#[cfg(windows)]
pub(super) fn seal_owner_with(
    owner: &mut transaction::Owner,
    operation: &SetupOperation,
    pointer: &Path,
    writer: impl FnOnce(&SetupOperation, &InstallationImage) -> Result<()>,
) -> Result<()> {
    owner.revalidate()?;
    ensure!(
        owner.active.operation == *operation,
        "inno_seal_refused: original operation differs"
    );
    ensure!(
        owner.active.stage
            == airk_core::install_record::setup_recovery::active::Stage::PairPublished,
        "inno_seal_refused: candidate not published"
    );
    let image = owner.candidate()?.clone();
    let actual = owner.existing(pointer)?.context("published I4 missing")?;
    ensure!(
        actual.pointer == image.pointer && actual.record == image.record,
        "inno_seal_refused: candidate I4 changed"
    );
    writer(operation, &image)
}

pub(super) fn resume_seal_required(pointer_written: bool, action: Action) -> bool {
    pointer_written && matches!(action, Action::RegisterLogin | Action::Start)
}

pub(super) fn require_start_custody(image: &InstallationImage) -> Result<()> {
    require_start_custody_with(image, |signing, paths| {
        verify_signature(signing, paths)
            .map(|_| ())
            .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))
    })
}

fn require_start_custody_with(
    image: &InstallationImage,
    signature: impl Fn(&Signing, &[&Path]) -> Result<()>,
) -> Result<()> {
    if image.record.installed_by.installer != Installer::Inno {
        return Ok(());
    }
    #[cfg(windows)]
    {
        let root = airk_process::directory::OpenedDirectory::open(Path::new(
            &image.record.locations.program,
        ))?;
        let raw =
            airk_ipc::private_record::read_private_at(&root, HANDOFF_FILE, MAX_HANDOFF_BYTES)?
                .context("installation_in_progress: finalized Inno custody is not sealed")?;
        let handoff = InnoHandoff::decode(&raw, image)
            .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
        handoff
            .validate_for(image)
            .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
        for image_file in [&handoff.uninstaller, &handoff.data] {
            let held = root.open_file(std::ffi::OsStr::new(&image_file.path))?;
            airk_ipc::endpoint::require_private_metadata_handle(&held)?;
            root.require_default_stream(std::ffi::OsStr::new(&image_file.path), &held)?;
            let actual = files::digest_file(
                &Path::new(&image.record.locations.program).join(&image_file.path),
            )?;
            ensure!(
                actual == (image_file.sha256, image_file.bytes),
                "inno_custody_unverified: finalized uninstaller files changed"
            );
        }
        signature(
            &image.record.signing,
            &[Path::new(&image.record.locations.program)
                .join(&handoff.uninstaller.path)
                .as_path()],
        )?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = signature;
        bail!("inno_custody_unverified: Windows-only installer identity")
    }
}

/// The I4 record is the split payload's pair identity: the placed `airk` and
/// `airk` must equal its digests and sizes. The payload carries no
/// `airk-runtime.json` (setup_role CONTRACT.md, platform wrappers).
#[cfg(windows)]
fn require_placed_executables(program: &Path, record: &InstallRecord) -> Result<()> {
    for executable in [&record.executables.airk, &record.executables.airkctl] {
        let placed = files::digest_file(&program.join(&executable.path))?;
        ensure!(
            placed == (executable.sha256, executable.bytes),
            "inno_seal_refused: placed executables differ from the install record"
        );
    }
    Ok(())
}

#[cfg(windows)]
fn write(operation: &SetupOperation, image: &InstallationImage) -> Result<()> {
    ensure!(
        image.record.installed_by.installer == Installer::Inno
            && image.record.installed_by.operation_id == operation.operation_id,
        "inno_seal_refused: original candidate identity differs"
    );
    let own = own_image()?;
    ensure!(
        own.1 == image.record.executables.airk.sha256 && image.record.version == VERSION,
        "inno_seal_refused: exact original native image required"
    );
    verify_signature(&image.record.signing, &[own.0.as_path()])
        .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
    let program = Path::new(&image.record.locations.program);
    require_placed_executables(program, &image.record)?;
    let root = airk_process::directory::OpenedDirectory::open(program)?;
    airk_ipc::endpoint::require_private_directory_handle(root.as_file())?;
    let mut candidates = Vec::new();
    for (index, entry) in std::fs::read_dir(program)?.enumerate() {
        ensure!(
            index < 8192,
            "inno_seal_refused: uninstaller inventory exceeds bound"
        );
        let entry = entry?;
        if let Some(name) = entry
            .file_name()
            .to_str()
            .filter(|name| is_uninstaller_name(name))
        {
            candidates.push(name.to_owned())
        }
    }
    ensure!(
        candidates.len() == 1,
        "inno_seal_refused: exactly one unins###.exe required"
    );
    let name = &candidates[0];
    let data = format!("{}.dat", name.strip_suffix(".exe").unwrap());
    let exe = root.open_file(std::ffi::OsStr::new(name))?;
    let dat = root.open_file(std::ffi::OsStr::new(&data))?;
    for (name, file) in [(name.as_str(), &exe), (data.as_str(), &dat)] {
        airk_ipc::endpoint::require_private_metadata_handle(file)?;
        root.require_default_stream(std::ffi::OsStr::new(name), file)?;
    }
    let observe = |name: &str| -> Result<Executable> {
        let (sha256, bytes) = files::digest_file(&program.join(name))?;
        Ok(Executable {
            path: name.into(),
            sha256,
            bytes,
        })
    };
    let handoff = InnoHandoff {
        schema: HANDOFF_SCHEMA.into(),
        install_id: image.record.install_id,
        operation_id: operation.operation_id,
        version: image.record.version.clone(),
        capability: ORIGINAL_OPERATION.into(),
        uninstaller: observe(name)?,
        data: observe(&data)?,
    };
    handoff
        .validate_for(image)
        .map_err(|error| anyhow::anyhow!("inno_seal_refused: {}", error.code()))?;
    verify_signature(&image.record.signing, &[program.join(name).as_path()])
        .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
    airk_ipc::private_record::write_owner_at(
        &root,
        HANDOFF_FILE,
        &canonical(&handoff),
        MAX_HANDOFF_BYTES,
        true,
    )?;
    Ok(())
}

#[cfg(all(test, windows))]
mod tests;

// SPDX-License-Identifier: Apache-2.0
//! Admission for a verified current-format Inno replacement in the same roots.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind,
    setup_recovery::{InstallationImage, active::Target},
};
use airk_installer::runtime_install::state_contract::release_version;
use airk_store::service::registry::{catalog, checkpoint, runtime_contract};
use std::{collections::HashSet, io::ErrorKind};

pub(super) fn is_replacement(operation: &SetupOperation) -> bool {
    operation.requested_by == "inno"
        && matches!(
            operation.kind,
            OperationKind::Repair | OperationKind::Upgrade
        )
}

pub(super) fn replacement_kind(
    installed: &InstallRecord,
    operation: &SetupOperation,
    version: &str,
) -> Result<OperationKind> {
    ensure!(
        operation.requested_by == "inno"
            && installed.installed_by.installer == Installer::Inno
            && installed.schema == RECORD_SCHEMA,
        "clean_break_uninstall_required: complete the original owned uninstall before replacing this installation"
    );
    ensure!(
        operation.locations == installed.locations,
        "in_place_locations_mismatch: use the installed program, data, state, cache and log locations"
    );
    ensure!(
        operation.options.delete_indexes == IndexDeletion::Keep,
        "in_place_reset_refused: an upgrade or repair must keep the installed data"
    );
    ensure!(
        installed.contracts.state == STATE_CONTRACT,
        "in_place_state_incompatible: the installation uses {}; this build requires {STATE_CONTRACT}",
        installed.contracts.state
    );
    let old = release_version(&installed.version)
        .with_context(|| format!("in_place_version_unverified: {}", installed.version))?;
    let new = release_version(version)
        .with_context(|| format!("in_place_version_unverified: {version}"))?;
    ensure!(
        new >= old,
        "in_place_downgrade_refused: AIRK {version} is older than the installed AIRK {}",
        installed.version
    );
    Ok(if new == old {
        OperationKind::Repair
    } else {
        OperationKind::Upgrade
    })
}

fn verify_persisted_state(control: &Path) -> Result<()> {
    runtime_contract::required_capabilities(control)?.require_supported(&catalog::capabilities())?;
    checkpoint::verify_retained_publication_formats(control)
}

pub(super) fn verify_state(control: &Path) -> Result<()> {
    verify_persisted_state(control)
        .context("in_place_state_incompatible: cannot read the retained catalog or index format")
}

pub(super) fn verify_kept_state(control: &Path) -> Result<()> {
    verify_persisted_state(control)
        .context("kept_data_format_unsupported: cannot read the airk-state/1 service registry, catalog or index format")
}

pub(super) fn verify_installation(setup: &Setup, installed: &Installed) -> Result<()> {
    let pointer_path = files::pointer_path()?;
    let program = Path::new(&installed.record.locations.program);
    // Check the package destinations before the wrapper can overwrite them.
    // Program ownership by itself does not authorize an unrelated file.
    for (_, path) in plan::roles(&installed.record.locations) {
        files::owned_folder(&path)?;
    }
    files::list_files(program)?;
    verify_existing(&pointer_path)?;
    let image = InstallationImage {
        pointer: installed.pointer.clone(),
        record: installed.record.clone(),
    };
    inno::require_start_custody(&image)?;
    let digest = transaction::approved_inventory(&pointer_path, installed)?
        .context("in_place_payload_unverified: the original Inno payload inventory has no completed setup proof")?;
    let original = files::read_inventory(&program.join(INVENTORY_FILE), digest)?;
    let record = &installed.record;
    ensure!(
        original.version == record.version
            && original.executables.airk == record.executables.airk.path
            && original.executables.airkctl == record.executables.airkctl.path,
        "in_place_payload_unverified: the original inventory names a different installed pair"
    );
    let replaced = setup.inventory.files.keys();
    let retired = original
        .files
        .keys()
        .filter(|relative| !setup.inventory.files.contains_key(*relative));
    for relative in replaced.chain(retired) {
        let path = plan::program_file(program, relative);
        for parent in path
            .ancestors()
            .skip(1)
            .take_while(|parent| *parent != program)
        {
            if parent.try_exists()? {
                files::owned_folder(parent)?;
            }
        }
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        let known = original.files.get(relative).with_context(|| {
            format!("in_place_payload_unverified: {relative} belongs to no verified payload")
        })?;
        airk_ipc::endpoint::require_owner_private(&path)?;
        ensure!(
            files::digest_file(&path)? == (known.sha256, known.bytes),
            "in_place_payload_unverified: {relative} changed since installation"
        );
    }
    verify_state(Path::new(&installed.record.locations.state))
}

fn retained_prior_inventory(
    setup: &Setup,
) -> Result<(PayloadInventory, airk_process::directory::OpenedDirectory)> {
    let owner = setup.owner.as_ref().context("setup owner missing")?;
    let Target::Place { publication } = &owner.active.target else {
        bail!("in-place replacement has no placement owner");
    };
    let prior = publication
        .prior
        .as_ref()
        .context("in-place replacement has no predecessor")?;
    ensure!(
        prior.record.locations == setup.operation.locations,
        "in_place_locations_mismatch: predecessor cleanup requires the original program root"
    );
    let pointer = files::pointer_path()?;
    let digest = airk_ipc::install_reader::completed_inventory(&pointer, prior)?
        .context("in_place_payload_unverified: the original Inno payload inventory has no completed setup proof")?;
    let program = owner
        .pinned_root("program")?
        .context("program root not pinned")?;
    let inventory = owner.prior_inventory(&program, digest)?;
    Ok((inventory, program))
}

pub(super) fn retain_prior_inventory(setup: &Setup) -> Result<()> {
    retained_prior_inventory(setup)?;
    Ok(())
}

pub(super) fn retire_prior_payload(setup: &Setup) -> Result<(usize, usize)> {
    use effects::program_files::{Removal, remove};

    let (prior, root) = retained_prior_inventory(setup)?;
    let obsolete: Vec<_> = prior
        .files
        .iter()
        .filter(|(relative, _)| !setup.inventory.files.contains_key(*relative))
        .collect();
    if obsolete.is_empty() {
        return Ok((0, 0));
    }
    let program = setup.program();
    // Windows resolves different spellings and short names to the same file.
    // Never retire a name that resolves to one of the verified placed files.
    let placed = setup
        .inventory
        .files
        .keys()
        .map(|relative| plan::program_file(&program, relative).canonicalize())
        .collect::<std::io::Result<HashSet<_>>>()?;
    let mut removed = 0;
    for &(relative, entry) in &obsolete {
        match plan::program_file(&program, relative).canonicalize() {
            Ok(path) if placed.contains(&path) => continue,
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("cannot resolve {relative}")),
        }
        match remove(&root, relative, entry.sha256, Some(entry.bytes))
            .with_context(|| format!("in_place_payload_unverified: cannot retire {relative}"))?
        {
            Removal::Absent => {}
            Removal::Removed => removed += 1,
            Removal::Changed => {
                bail!("in_place_payload_unverified: {relative} changed since installation")
            }
        }
    }
    #[cfg(windows)]
    let folders = retire_prior_folders(
        &root,
        &setup.inventory,
        &obsolete
            .into_iter()
            .map(|(relative, _)| relative.clone())
            .collect::<Vec<_>>(),
    )?;
    #[cfg(not(windows))]
    let folders = 0;
    Ok((removed, folders))
}

#[cfg(windows)]
fn retire_prior_folders(
    root: &airk_process::directory::OpenedDirectory,
    incoming: &PayloadInventory,
    obsolete: &[String],
) -> Result<usize> {
    use effects::program_files::{open_folder, remove_folder};

    let incoming_names: Vec<_> = incoming.files.keys().cloned().collect();
    let incoming_folders = plan::program_folders(&incoming_names)
        .into_iter()
        .map(|name| open_folder(root, &name))
        .collect::<Result<Vec<_>>>()?;
    let needed = incoming_folders
        .iter()
        .map(|folder| folder.identity())
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut removed = 0;
    for directory in plan::program_folders(obsolete) {
        let result = (|| -> Result<bool> {
            let identity = open_folder(root, &directory)?.identity()?;
            // Compare the native objects so case differences and short names
            // cannot retire a directory needed by the placed payload.
            if needed.contains(&identity) {
                return Ok(false);
            }
            remove_folder(root, &directory, identity)?;
            Ok(true)
        })();
        match result {
            Ok(true) => removed += 1,
            Ok(false) => {}
            Err(error)
                if error.downcast_ref::<std::io::Error>().is_some_and(|error| {
                    matches!(
                        error.kind(),
                        ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
                    )
                }) => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot retire program directory {directory}"));
            }
        }
    }
    Ok(removed)
}

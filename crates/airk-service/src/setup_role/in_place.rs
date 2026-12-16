// SPDX-License-Identifier: Apache-2.0
//! Admission for a verified same-package replacement at the same roots.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind,
    setup_recovery::{InstallationImage, active::Target},
};
use airk_installer::runtime_install::state_contract::release_version;
use airk_store::service::registry::{catalog, checkpoint, runtime_contract};
use std::{collections::HashSet, io::ErrorKind};

fn replacement_package(requester: &str) -> Option<(plan::Host, Installer)> {
    match requester {
        "inno" => Some((plan::Host::Windows, Installer::Inno)),
        "install-sh" => Some((plan::Host::Linux, Installer::InstallSh)),
        "dmg" => Some((plan::Host::Macos, Installer::Dmg)),
        _ => None,
    }
}

fn requested_replacement(operation: &SetupOperation) -> Option<(plan::Host, Installer)> {
    match operation.kind {
        OperationKind::Repair | OperationKind::Upgrade => {
            replacement_package(&operation.requested_by)
        }
        _ => None,
    }
}

pub(super) fn is_unix_installer_request(host: plan::Host, operation: &SetupOperation) -> bool {
    matches!(
        replacement_package(&operation.requested_by),
        Some((plan::Host::Linux, Installer::InstallSh)) if host == plan::Host::Linux
    ) || matches!(
        replacement_package(&operation.requested_by),
        Some((plan::Host::Macos, Installer::Dmg)) if host == plan::Host::Macos
    )
}

pub(super) fn same_package(
    host: plan::Host,
    operation: &SetupOperation,
    installed: &InstallRecord,
) -> bool {
    replacement_package(&operation.requested_by) == Some((host, installed.installed_by.installer))
}

pub(super) fn is_replacement_request(operation: &SetupOperation) -> bool {
    requested_replacement(operation).is_some()
}

pub(super) fn is_unix_replacement(operation: &SetupOperation, installed: &InstallRecord) -> bool {
    requested_replacement(operation).is_some_and(|(host, installer)| {
        host != plan::Host::Windows && installer == installed.installed_by.installer
    })
}

pub(super) fn replacement_kind(
    host: plan::Host,
    installed: &InstallRecord,
    operation: &SetupOperation,
    version: &str,
) -> Result<OperationKind> {
    ensure!(
        same_package(host, operation, installed) && installed.schema == RECORD_SCHEMA,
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

fn verify_persisted_state(control: &Path) -> Result<Vec<Leftover>> {
    runtime_contract::required_capabilities(control)?.require_supported(&catalog::capabilities())?;
    Ok(checkpoint::verify_retained_publication_formats(control)?
        .into_iter()
        .map(|entry| Leftover {
            item: entry.name,
            reason: format!(
                "index storage is unavailable at {}",
                entry.storage.display()
            ),
            restarts_old_service: false,
        })
        .collect())
}

pub(super) fn verify_state(control: &Path) -> Result<Vec<Leftover>> {
    verify_persisted_state(control)
        .context("in_place_state_incompatible: cannot read the retained catalog or index format")
}

pub(super) fn verify_kept_state(control: &Path) -> Result<Vec<Leftover>> {
    verify_persisted_state(control)
        .context("kept_data_format_unsupported: cannot read the airk-state/1 service registry, catalog or index format")
}

#[cfg(any(unix, test))]
pub(super) fn unix_package_metadata_allowed(
    is_file: bool,
    uid: u32,
    effective_uid: u32,
    mode: u32,
    links: u64,
) -> bool {
    is_file && uid == effective_uid && links == 1 && mode & 0o022 == 0
}

pub(super) fn require_replacement_payload(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        airk_ipc::endpoint::require_owner_private(path)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::symlink_metadata(path)?;
        ensure!(
            unix_package_metadata_allowed(
                metadata.is_file(),
                metadata.uid(),
                // SAFETY: geteuid has no pointer arguments or failure mode.
                unsafe { libc::geteuid() },
                metadata.mode(),
                metadata.nlink(),
            ),
            "file is not an owned, single-link package payload"
        );
        Ok(())
    }
}

/// The old images can be absent after quarantine. Each image that still exists
/// has to match the original I4 record before its replacement is authorized.
fn verify_repairable_executables(program: &Path, record: &InstallRecord) -> Result<()> {
    let mut present = Vec::new();
    for executable in [&record.executables.airk, &record.executables.airkctl] {
        let path = plan::program_file(program, &executable.path);
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| path.display().to_string()),
            Ok(_) => {}
        }
        let (digest, bytes) = files::digest_file(&path).with_context(|| {
            format!(
                "in_place_payload_unverified: {} could not be verified",
                executable.path
            )
        })?;
        ensure!(
            (digest, bytes) == (executable.sha256, executable.bytes),
            "in_place_payload_unverified: {} changed since installation",
            executable.path
        );
        present.push(path);
    }
    if !present.is_empty() {
        let paths: Vec<_> = present.iter().map(PathBuf::as_path).collect();
        verify_signature(&record.signing, &paths)
            .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
    }
    Ok(())
}

pub(super) fn verify_installation(setup: &Setup, installed: &Installed) -> Result<()> {
    let pointer_path = files::pointer_path()?;
    let program = Path::new(&installed.record.locations.program);
    // Check the package destinations before the wrapper can overwrite them.
    // Program ownership by itself does not authorize an unrelated file.
    for (role, path) in plan::roles(&installed.record.locations) {
        if matches!(role, "cache" | "logs") && !path.try_exists()? {
            let parent =
                files::existing_ancestor(&path).context("folder has no existing parent")?;
            files::safe_parent(&parent)?;
        } else {
            files::owned_folder(&path).with_context(|| {
                format!(
                    "setup_owner_refused: restore the original {role} folder at {}",
                    path.display()
                )
            })?;
        }
    }
    let unix = is_unix_installer_request(setup.host, &setup.operation);
    if !unix {
        files::list_files(program)?;
    }
    verify_repairable_executables(program, &installed.record)?;
    let image = InstallationImage {
        pointer: installed.pointer.clone(),
        record: installed.record.clone(),
    };
    inno::require_repair_custody(&image)?;
    let digest = transaction::approved_inventory(&pointer_path, installed)?
        .context("in_place_payload_unverified: the original package payload inventory has no completed setup proof")?;
    let original = files::read_inventory(&program.join(INVENTORY_FILE), digest)?;
    let record = &installed.record;
    ensure!(
        original.version == record.version
            && original.executables.airk == record.executables.airk.path
            && original.executables.airkctl == record.executables.airkctl.path,
        "in_place_payload_unverified: the original inventory names a different installed pair"
    );
    if setup.host == plan::Host::Macos && unix {
        super::unix_replacement::verify_original_app(program, &original)?;
    }
    let replaced = setup.inventory.files.keys();
    let retired = original
        .files
        .keys()
        .filter(|relative| !unix && !setup.inventory.files.contains_key(*relative));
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
        let known = original.files.get(relative);
        if !unix && known.is_none() {
            bail!("in_place_payload_unverified: {relative} belongs to no verified payload");
        }
        let inspect = || {
            require_replacement_payload(&path)?;
            files::digest_file(&path)
        };
        let actual = if is_unix_installer_request(setup.host, &setup.operation) {
            inspect().with_context(|| {
                format!("in_place_payload_unverified: {relative} could not be verified")
            })?
        } else {
            inspect()?
        };
        if unix
            && setup
                .inventory
                .files
                .get(relative)
                .is_some_and(|entry| actual == (entry.sha256, entry.bytes))
        {
            continue;
        }
        let known = known.with_context(|| {
            format!("in_place_payload_unverified: {relative} belongs to no verified payload")
        })?;
        ensure!(
            actual == (known.sha256, known.bytes),
            "in_place_payload_unverified: {relative} changed since installation"
        );
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn verify_interrupted_inno_destinations(setup: &Setup) -> Result<()> {
    let owner = setup.owner.as_ref().context("setup owner missing")?;
    let Target::Place { publication } = &owner.active.target else {
        bail!("removal cannot be replaced by Inno placement");
    };
    let program = setup.program();
    if !program.try_exists()? {
        return Ok(());
    }
    files::list_files(&program)?;
    let original = if let Some(prior) = &publication.prior {
        let pointer = files::pointer_path()?;
        let digest = airk_ipc::install_reader::setup_inventory(&pointer, prior)?
            .context("interrupted Inno placement has no original inventory proof")?;
        let held = airk_process::directory::OpenedDirectory::open(&program)?;
        Some(owner.prior_inventory(&held, digest)?)
    } else {
        None
    };
    for (relative, candidate) in &setup.inventory.files {
        let path = plan::program_file(&program, relative);
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| path.display().to_string()),
            Ok(_) => {}
        }
        require_replacement_payload(&path)?;
        let observed = files::digest_file(&path)?;
        let previous_matches = original
            .as_ref()
            .and_then(|inventory| inventory.files.get(relative))
            .is_some_and(|file| observed == (file.sha256, file.bytes));
        ensure!(
            previous_matches || observed == (candidate.sha256, candidate.bytes),
            "in_place_payload_unverified: {relative} differs from both approved packages"
        );
    }
    let inventory = program.join(INVENTORY_FILE);
    if inventory.try_exists()? {
        let digest = files::digest_file(&inventory)?.0;
        let previous = publication
            .prior
            .as_ref()
            .map(|image| airk_ipc::install_reader::setup_inventory(&files::pointer_path()?, image))
            .transpose()?
            .flatten();
        ensure!(
            digest == setup.operation.payload_inventory_sha256 || previous == Some(digest),
            "in_place_payload_unverified: {INVENTORY_FILE} differs from both approved packages"
        );
    }
    Ok(())
}

pub(super) fn retained_prior_inventory(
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
    let digest = airk_ipc::install_reader::setup_inventory(&pointer, prior)?
        .context("in_place_payload_unverified: the original package payload inventory has no completed setup proof")?;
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

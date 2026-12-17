// SPDX-License-Identifier: Apache-2.0
//! Safe retirement of retained CLI payload copies after a refusal or settlement.
use super::*;
use airk_core::install_record::setup_recovery::{
    MAX_RECOVERY_BYTES,
    active::{ActiveSetup, Stage, Target},
};
use airk_ipc::private_record;
use airk_process::directory::OpenedDirectory;
use std::{ffi::OsStr, io};

const FOLDER: &str = "removal-operations";

fn folder(pointer: &Path, operation_id: Incarnation) -> Result<PathBuf> {
    Ok(pointer
        .parent()
        .context("installation authority parent missing")?
        .join(FOLDER)
        .join(format!("airk-setup-{operation_id}")))
}

#[cfg(unix)]
pub(super) struct RetainedUnixRemoval {
    pub request: PathBuf,
    pub image: PathBuf,
}

/// A newer Mac installer can act for the saved removal, under the original
/// Developer ID and exact active owner. Other platforms keep the pinned-image path.
pub(super) fn newer_macos_removal(active: &ActiveSetup) -> bool {
    use airk_installer::runtime_install::state_contract::release_version;

    let Target::Remove { installation } = &active.target else {
        return false;
    };
    cfg!(target_os = "macos")
        && active.operation.requested_by == "airkctl"
        && installation.record.installed_by.installer == Installer::Dmg
        && matches!(installation.record.signing, Signing::Macos { .. })
        && matches!(
            (release_version(setup_version()), release_version(&installation.record.version)),
            (Ok(current), Ok(old)) if current > old
        )
}

#[cfg(unix)]
fn read_recovery_record(
    custody: &OpenedDirectory,
    folder: &Path,
    name: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>> {
    use std::{io::Read, os::unix::fs::MetadataExt};

    let path = folder.join(name);
    let read = || -> Result<Option<Vec<u8>>> {
        let file = match custody.open_file(OsStr::new(name)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        airk_ipc::endpoint::require_private_metadata_handle(&file).with_context(|| format!(
            "expected a regular owner-private record with mode 0600 and one link (UID {}, mode {:04o}, links {})",
            metadata.uid(), metadata.mode() & 0o7777, metadata.nlink()
        ))?;
        #[cfg(target_os = "macos")]
        airk_ipc::endpoint::require_no_granting_acl(&file)?;
        ensure!(metadata.len() <= limit as u64, "record exceeds byte limit");
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= limit, "record exceeds byte limit");
        Ok(Some(bytes))
    };
    read().with_context(|| format!("retained removal record {}", path.display()))
}

#[cfg(unix)]
fn verify_recovery_executable(
    custody: &OpenedDirectory,
    folder: &Path,
    executable: &airk_core::install_record::Executable,
) -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let relative = Path::new(&executable.path);
    let image = folder.join("recovery-program").join(relative);
    let verify = || -> Result<()> {
        let mut parent = custody.open_child(OsStr::new("recovery-program"))?;
        airk_ipc::endpoint::require_private_directory_handle(parent.as_file())?;
        for component in relative
            .parent()
            .context("retained service parent missing")?
        {
            parent = parent.open_child(component)?;
            airk_ipc::endpoint::require_private_directory_handle(parent.as_file())?;
        }
        let source = parent.open_file(
            relative
                .file_name()
                .context("retained service name missing")?,
        )?;
        let meta = source.metadata()?;
        // SAFETY: geteuid has no pointer arguments or failure mode.
        let uid = unsafe { libc::geteuid() };
        ensure!(meta.is_file(), "not a regular executable");
        ensure!(
            meta.uid() == uid,
            "foreign owner UID {} (expected {uid})",
            meta.uid()
        );
        ensure!(
            meta.nlink() == 1,
            "expected one link, found {}",
            meta.nlink()
        );
        ensure!(
            meta.mode() & 0o7022 == 0 && meta.mode() & 0o100 != 0,
            "mode {:04o} must grant owner execution without special bits or foreign writes",
            meta.mode() & 0o7777
        );
        #[cfg(target_os = "macos")]
        {
            for ancestor in parent
                .ancestor_files()
                .chain(std::iter::once(parent.as_file()))
            {
                airk_ipc::endpoint::require_no_granting_acl(ancestor)?;
            }
            airk_ipc::endpoint::require_no_granting_acl(&source)?;
        }
        ensure!(
            meta.len() == executable.bytes
                && files::digest_open_file(source)? == (executable.sha256, executable.bytes),
            "bytes differ from the original installation"
        );
        Ok(())
    };
    verify().with_context(|| format!("retained removal executable {}", image.display()))?;
    Ok(image)
}

#[cfg(unix)]
pub(super) fn retained_unix_removal(
    pointer: &Path,
    active: &ActiveSetup,
    requested: Option<&Path>,
) -> Result<Option<RetainedUnixRemoval>> {
    use airk_core::install_record::{
        MAX_POINTER_BYTES, MAX_RECORD_BYTES, MAX_SETUP_OPERATION_BYTES,
        payload_inventory::MAX_INVENTORY_BYTES,
        setup_recovery::active::{EXPECTED_POINTER_FILE, EXPECTED_RECORD_FILE},
    };

    let Target::Remove { installation } = &active.target else {
        return Ok(None);
    };
    let operation = &active.operation;
    if operation.requested_by != "airkctl" || active.stage == Stage::Settled && requested.is_none()
    {
        return Ok(None);
    }
    let durable = folder(pointer, operation.operation_id)?;
    let temporary = std::env::temp_dir().canonicalize()?.join(
        durable
            .file_name()
            .context("removal recovery folder name missing")?,
    );
    for folder in [durable, temporary] {
        if requested.is_some_and(|path| path.parent() != Some(folder.as_path())) {
            continue;
        }
        let custody = match OpenedDirectory::open(&folder) {
            Ok(custody) => custody,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("retained removal folder {}", folder.display()));
            }
        };
        airk_ipc::endpoint::require_private_directory_handle(custody.as_file()).with_context(
            || {
                format!(
                    "retained removal folder {} must be owner-private",
                    folder.display()
                )
            },
        )?;
        #[cfg(target_os = "macos")]
        airk_ipc::endpoint::require_no_granting_acl(custody.as_file())
            .with_context(|| format!("retained removal folder {}", folder.display()))?;
        let mut request = None;
        for name in ["operation-request.json", "operation.json"] {
            if let Some(bytes) =
                read_recovery_record(&custody, &folder, name, MAX_SETUP_OPERATION_BYTES)?
            {
                let path = folder.join(name);
                ensure!(
                    files::digest_bytes(&bytes) == active.operation_sha256
                        && SetupOperation::decode(&bytes, active.admitted_unix_ms)
                            .is_ok_and(|saved| saved == *operation),
                    "retained removal request {} differs from the admitted operation",
                    path.display()
                );
                if requested.is_none_or(|requested| requested == path) {
                    request.get_or_insert(path);
                }
            }
        }
        let request = request.with_context(|| {
            format!(
                "no matching saved operation.json or operation-request.json in {}",
                folder.display()
            )
        })?;
        let inventory_path = folder.join(INVENTORY_FILE);
        let raw = read_recovery_record(&custody, &folder, INVENTORY_FILE, MAX_INVENTORY_BYTES)?
            .with_context(|| {
                format!(
                    "retained removal inventory {} is missing",
                    inventory_path.display()
                )
            })?;
        let inventory = PayloadInventory::decode(&raw, operation.payload_inventory_sha256)
            .with_context(|| format!("retained removal inventory {}", inventory_path.display()))?;
        let record = &installation.record;
        let executable = &record.executables.airk;
        ensure!(
            inventory.version == record.version
                && inventory.signing.as_ref() == Some(&record.signing)
                && inventory.executables.airk == executable.path
                && inventory
                    .files
                    .get(&executable.path)
                    .is_some_and(|entry| entry.bytes == executable.bytes
                        && entry.sha256 == executable.sha256),
            "retained removal inventory {} differs from the installation",
            inventory_path.display()
        );
        if newer_macos_removal(active) {
            for (name, limit, expected) in [
                (
                    EXPECTED_POINTER_FILE,
                    MAX_POINTER_BYTES,
                    canonical(&installation.pointer),
                ),
                (EXPECTED_RECORD_FILE, MAX_RECORD_BYTES, canonical(record)),
            ] {
                ensure!(
                    read_recovery_record(&custody, &folder, name, limit)?.as_deref()
                        == Some(expected.as_slice()),
                    "retained removal snapshot {} differs from the admitted installation",
                    folder.join(name).display()
                );
            }
        }
        let image = if active.stage == Stage::Settled {
            // Settlement may already have pruned the old recovery payload.
            folder.join("recovery-program").join(&executable.path)
        } else {
            verify_recovery_executable(&custody, &folder, executable)?
        };
        return Ok(Some(RetainedUnixRemoval { request, image }));
    }
    Ok(None)
}

#[cfg(unix)]
pub(super) fn retained_unix_command(
    pointer: &Path,
    active: &ActiveSetup,
) -> Result<Option<String>> {
    let Some(retained) = retained_unix_removal(pointer, active, None)? else {
        return Ok(None);
    };
    let quote = |path: &Path| {
        path.to_str()
            .map(Setup::posix_quote)
            .context("non-UTF-8 recovery path")
    };
    let request = quote(&retained.request)?;
    let command = if newer_macos_removal(active) {
        format!("'./Install AIRK.command' --resume {request}")
    } else {
        format!(
            "{} __airk_role setup --operation {request}",
            quote(&retained.image)?
        )
    };
    Ok(Some(command))
}

pub(super) fn prune(pointer: &Path, operation: &SetupOperation) -> Result<Option<Leftover>> {
    if operation.requested_by != "airkctl" || !plan::removes(operation.kind) {
        return Ok(None);
    }
    let folder = folder(pointer, operation.operation_id)?;
    if std::fs::symlink_metadata(&folder)
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return Ok(None);
    }
    let cleanup = (|| -> Result<Vec<String>> {
        let held = OpenedDirectory::open(&folder)?;
        airk_ipc::endpoint::require_private_directory_handle(held.as_file())?;
        let original = canonical(operation);
        let mut matched = false;
        for name in ["operation-request.json", "operation.json"] {
            if let Some(raw) = private_record::read_private_at(
                &held,
                name,
                airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
            )? {
                ensure!(raw == original, "retained recovery request changed");
                matched = true;
            }
        }
        ensure!(matched, "retained recovery request is missing");
        let inventory = files::read_inventory(
            &folder.join(INVENTORY_FILE),
            operation.payload_inventory_sha256,
        )?;
        private_record::prune_removal_copy(&folder, &inventory)
    })();
    let reason = match cleanup {
        Ok(remaining) if remaining.is_empty() => return Ok(None),
        Ok(remaining) => remaining.join(", "),
        Err(error) => format!("{error:#}"),
    };
    Ok(Some(Leftover {
        item: folder.join("recovery-program").display().to_string(),
        reason: bounded(format!("CLI removal recovery copy preserved: {reason}")),
        restarts_old_service: false,
    }))
}

pub(super) fn requires_inno_finish(owner: &ActiveSetup) -> bool {
    cfg!(windows)
        && matches!(&owner.target, Target::Remove { installation }
        if installation.record.installed_by.installer == Installer::Inno)
}

fn refused_operation(
    root: &OpenedDirectory,
    name: &OsStr,
    id: Incarnation,
) -> Result<Option<SetupOperation>> {
    let custody = root.open_child(name)?;
    airk_ipc::endpoint::require_private_directory_handle(custody.as_file())?;
    let Some(error) = private_record::read_private_at(&custody, "error.txt", 16 * 1024)? else {
        return Ok(None);
    };
    if !error.starts_with(b"removal_not_started:") {
        return Ok(None);
    }
    let Some(raw) = private_record::read_private_at(
        &custody,
        "operation.json",
        airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
    )?
    else {
        return Ok(None);
    };
    let preview: SetupOperation = serde_json::from_slice(&raw)?;
    let operation = SetupOperation::decode(&raw, preview.created_unix_ms)
        .map_err(|error| anyhow::anyhow!("refused recovery request: {}", error.code()))?;
    ensure!(
        canonical(&operation) == raw && operation.operation_id == id,
        "refused recovery request changed"
    );
    let receipt = files::read_receipt(Path::new(&operation.locations.state), &id)?;
    Ok(receipt
        .as_ref()
        .filter(|receipt| receipt.closed && receipt.failure.is_some())
        .filter(|receipt| {
            transaction::removal_receipt_before_effects(&operation, Some(receipt), true)
        })
        .map(|_| operation))
}

pub(super) fn sweep(pointer: &Path, incoming: Incarnation) -> Result<Vec<Leftover>> {
    let base = pointer
        .parent()
        .context("installation authority parent missing")?;
    let authority = OpenedDirectory::open(base)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let root = match authority.open_child(OsStr::new(FOLDER)) {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    airk_ipc::endpoint::require_private_directory_handle(root.as_file())?;
    let active = transaction::read_active(pointer)?.map(|(active, _)| active);
    let live_identity = transaction::native(&authority)?;
    let mut notices = Vec::new();
    for (index, entry) in std::fs::read_dir(base.join(FOLDER))?.enumerate() {
        ensure!(
            index < 8192,
            "too many CLI removal recovery folders to inspect"
        );
        let name = entry?.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|name| name.strip_prefix("airk-setup-"))
            .and_then(|id| id.parse::<Incarnation>().ok())
        else {
            continue;
        };
        if id == incoming {
            continue;
        }
        let owner = if let Some(current) = active
            .as_ref()
            .filter(|active| active.operation.operation_id == id)
        {
            Some(current.clone())
        } else {
            let path = base.join("setup-history").join(format!("{id}.json"));
            transaction::optional(&path, MAX_RECOVERY_BYTES)?
                .map(|raw| -> Result<ActiveSetup> {
                    let preview: ActiveSetup = serde_json::from_slice(&raw)?;
                    ActiveSetup::decode(&raw, &preview.operation)
                        .map_err(|error| anyhow::anyhow!("archived removal: {}", error.code()))
                })
                .transpose()?
        };
        let Some(owner) = owner else {
            if let Some(operation) = refused_operation(&root, &name, id)?
                && let Some(notice) = prune(pointer, &operation)?
            {
                super::predecessor_roster::retain_bounded(&mut notices, notice, &base.join(FOLDER));
            }
            continue;
        };
        if owner.stage != Stage::Settled || !matches!(owner.target, Target::Remove { .. }) {
            continue;
        }
        ensure!(
            owner.operation.operation_id == id && owner.authority_root.matches_live(&live_identity),
            "CLI removal history identity changed"
        );
        if requires_inno_finish(&owner)
            && !std::fs::symlink_metadata(
                Path::new(&owner.operation.locations.program)
                    .join(airk_core::install_record::inno_handoff::HANDOFF_FILE),
            )
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            continue;
        }
        if let Some(notice) = prune(pointer, &owner.operation)? {
            super::predecessor_roster::retain_bounded(&mut notices, notice, &base.join(FOLDER));
        }
    }
    Ok(notices)
}

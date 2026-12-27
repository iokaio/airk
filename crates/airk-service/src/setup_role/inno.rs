// SPDX-License-Identifier: Apache-2.0
//! One finalized Inno EXE/DAT custody owner for pending start and outer recheck.
use super::*;
#[cfg(windows)]
use airk_core::install_record::inno_handoff::{
    HANDOFF_FILE, HANDOFF_SCHEMA, MAX_HANDOFF_BYTES, ORIGINAL_OPERATION, is_uninstaller_name,
};
use airk_core::install_record::{inno_handoff::InnoHandoff, setup_recovery::InstallationImage};

#[cfg(windows)]
pub(super) mod locked_data;
#[cfg(windows)]
pub(super) mod registration;
#[cfg(windows)]
mod temporaries;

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

#[cfg(windows)]
fn approved_removal_digest(pointer: &Path, owner: &transaction::Owner) -> Result<Sha256Digest> {
    let digest = owner.active.operation.payload_inventory_sha256;
    ensure!(
        airk_ipc::install_reader::completed_inventory(pointer, retired_image(owner)?)?
            == Some(digest),
        "the retired payload inventory has no matching original installation receipt"
    );
    Ok(digest)
}

/// Older Inno versions retained the removal's inventory only alongside its
/// exact original operation, under the native user's local application data.
#[cfg(windows)]
fn legacy_removal_inventory(pointer: &Path, operation: &SetupOperation) -> Result<Option<Vec<u8>>> {
    let Some((_, folder)) = retained_request(pointer, operation)? else {
        return Ok(None);
    };
    private_record::read_private_at(
        &folder,
        INVENTORY_FILE,
        airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
    )
}

#[cfg(windows)]
pub(super) fn retained_request(
    pointer: &Path,
    operation: &SetupOperation,
) -> Result<Option<(PathBuf, OpenedDirectory)>> {
    retained_request_where(pointer, operation, |_, _, _| true)
}

#[cfg(windows)]
pub(super) fn retain_recovery_shortcut(
    pointer: &Path,
    operation: &SetupOperation,
    custody: &OpenedDirectory,
    digest: Sha256Digest,
) -> Result<()> {
    if let Some((_, folder)) = retained_request_where(pointer, operation, |_, folder, _| {
        super::shortcuts::has_recovery_intent(folder)
    })? {
        super::shortcuts::retain_intent(&folder, custody, digest)?;
    }
    Ok(())
}

#[cfg(windows)]
fn retained_request_where(
    pointer: &Path,
    operation: &SetupOperation,
    accept: impl Fn(&OpenedDirectory, &OpenedDirectory, &Path) -> bool,
) -> Result<Option<(PathBuf, OpenedDirectory)>> {
    use airk_core::install_record::MAX_SETUP_OPERATION_BYTES;
    let local = pointer
        .ancestors()
        .nth(3)
        .context("local setup recovery parent missing")?;
    let root = OpenedDirectory::open(local)?;
    let key = format!("airk-setup-{}", operation.operation_id);
    let expected = canonical(operation);
    for (index, entry) in std::fs::read_dir(local)?.enumerate() {
        ensure!(
            index < 8192,
            "too many entries to locate the original setup recovery folder"
        );
        let name = entry?.file_name();
        if !name
            .to_str()
            .and_then(|name| name.strip_prefix("airk-setup-recovery-"))
            .is_some_and(|id| id.parse::<Incarnation>().is_ok())
        {
            continue;
        }
        let Ok(outer) = root.open_child(&name) else {
            continue;
        };
        let Ok(folder) = outer.open_child(OsStr::new(&key)) else {
            continue;
        };
        let location = local.join(&name);
        if !accept(&outer, &folder, &location) {
            continue;
        }
        for request in ["operation-request.json", "operation.json"] {
            if private_record::read_private_at(&folder, request, MAX_SETUP_OPERATION_BYTES)?
                .as_deref()
                == Some(expected.as_slice())
            {
                return Ok(Some((location.join(&key).join(request), folder)));
            }
        }
    }
    Ok(None)
}

#[cfg(windows)]
pub(super) fn retained_removal_kit(
    pointer: &Path,
    owner: &transaction::Owner,
) -> Result<Option<(PathBuf, PathBuf)>> {
    let expected = &retired_image(owner)?.record.executables.airk;
    let operation = &owner.active.operation;
    let found = retained_request_where(pointer, operation, |outer, folder, _| {
        let check = || -> Result<()> {
            airk_ipc::endpoint::require_private_directory_handle(outer.as_file())?;
            airk_ipc::endpoint::require_private_directory_handle(folder.as_file())?;
            verify_wrapper_digest(hold_wrapper_file(outer, "airk-setup.exe")?, expected)?;
            let inventory = private_record::read_private_at(
                folder,
                INVENTORY_FILE,
                airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
            )?
            .context("retained inventory missing")?;
            let _inventory =
                PayloadInventory::decode(&inventory, operation.payload_inventory_sha256)?;
            Ok(())
        };
        check().is_ok()
    })?;
    let Some((request, _)) = found else {
        return Ok(None);
    };
    let image = request
        .parent()
        .context("retained request parent missing")?
        .with_file_name("airk-setup.exe");
    Ok(Some((request, image)))
}

#[cfg(windows)]
pub(super) fn retained_removal_command(
    pointer: &Path,
    owner: &transaction::Owner,
) -> Result<Option<String>> {
    let Some((request, recovery)) = retained_removal_kit(pointer, owner)? else {
        return Ok(None);
    };
    let Some(program) = owner.pinned_root("program")? else {
        return Ok(None);
    };
    let image = retired_image(owner)?;
    let Some(raw) = retired_handoff(&program, image)? else {
        return Ok(None);
    };
    let handoff = InnoHandoff::decode(&raw, image)
        .map_err(|error| anyhow::anyhow!("invalid Inno handoff: {}", error.code()))?;
    verify_wrapper_pair(&program, &handoff, false)?;
    let exe = Path::new(&owner.active.operation.locations.program).join(handoff.uninstaller.path);
    let literal = |path: &Path| -> Result<String> {
        let path = path
            .to_str()
            .context("uninstall recovery path is not UTF-8")?;
        ensure!(
            !path.chars().any(char::is_control),
            "invalid uninstall recovery path"
        );
        let mut escaped = String::with_capacity(path.len());
        for character in path.chars() {
            escaped.push(character);
            if matches!(
                character,
                '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}'
            ) {
                escaped.push(character);
            }
        }
        Ok(escaped)
    };
    Ok(Some(format!(
        "& '{}' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART '/AIRKOPERATION={}' '/AIRKRECOVERYIMAGE={}'",
        literal(&exe)?,
        literal(&request)?,
        literal(&recovery)?
    )))
}

#[cfg(windows)]
fn remove_handoff(root: &OpenedDirectory, raw: &[u8]) -> Result<()> {
    let result = effects::program_files::remove(
        root,
        HANDOFF_FILE,
        files::digest_bytes(raw),
        Some(raw.len() as u64),
    )?;
    ensure!(
        result != effects::program_files::Removal::Changed,
        "handoff changed"
    );
    Ok(())
}

#[cfg(windows)]
pub(super) struct RetiredProgram {
    root: OpenedDirectory,
    path: PathBuf,
    handoff: Option<Vec<u8>>,
    wrapper_files: Vec<Executable>,
    uninstaller: Option<String>,
    folders: Vec<(String, airk_process::directory::ObjectIdentity)>,
}

#[cfg(windows)]
impl RetiredProgram {
    pub(super) fn uninstaller(&self) -> Option<&str> {
        self.uninstaller.as_deref()
    }

    pub(super) fn clear(self) -> Result<()> {
        for (directory, identity) in self.folders {
            if let Err(error) =
                effects::program_files::remove_folder(&self.root, &directory, identity)
                && !is_missing(&error)
            {
                return Err(error).with_context(|| format!("retired directory {directory}"));
            }
        }
        for file in self.wrapper_files {
            let result = effects::program_files::remove(
                &self.root,
                &file.path,
                file.sha256,
                Some(file.bytes),
            )
            .with_context(|| format!("could not retire original uninstaller file {}", file.path))?;
            ensure!(
                result != effects::program_files::Removal::Changed,
                "retired uninstaller file {} changed",
                file.path
            );
        }
        if let Some(raw) = self.handoff {
            remove_handoff(&self.root, &raw)?;
        }
        ensure!(
            files::absent_or_empty(&self.path)?,
            "unverified entries remain in {}",
            self.path.display()
        );
        Ok(())
    }
}

/// Inspect the whole retired location before modifying anything. Opened
/// directories pin the names during verification. Only their observed
/// identities can be removed after the verification pins are dropped.
#[cfg(windows)]
pub(super) fn reusable_program(
    pointer: &Path,
    owner: &transaction::Owner,
) -> Result<Option<RetiredProgram>> {
    let Some(root) = owner.pinned_root("program")? else {
        return Ok(None);
    };
    let path = PathBuf::from(&owner.active.operation.locations.program);
    let (files, folders) = files::list_program(&path)?;
    if files.is_empty() && folders.is_empty() {
        return Ok(None);
    }
    let mut wrapper_files = Vec::new();
    let mut uninstaller = None;
    let handoff = if files.is_empty() {
        None
    } else {
        let image = retired_image(owner)?;
        let Ok(Some(raw)) = retired_handoff(&root, image) else {
            return Ok(None);
        };
        let sealed = InnoHandoff::decode(&raw, image)
            .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
        let messages = messages_name(&sealed);
        if files.iter().any(|name| {
            name != HANDOFF_FILE
                && name != &sealed.uninstaller.path
                && name != &sealed.data.path
                && name != &messages
        }) {
            return Ok(None);
        }
        let exe = path.join(&sealed.uninstaller.path);
        let exe = exe
            .to_str()
            .context("retired uninstaller path is not UTF-8")?;
        ensure!(
            !exe.chars().any(char::is_control),
            "invalid retired uninstaller path"
        );
        uninstaller = Some(exe.to_owned());
        for expected in [sealed.uninstaller, sealed.data] {
            if files.contains(&expected.path) {
                verify_wrapper_digest(hold_wrapper_file(&root, &expected.path)?, &expected)?;
                wrapper_files.push(expected);
            }
        }
        if files.contains(&messages) {
            ensure!(
                wrapper_files.len() == 2,
                "retired uninstaller file {messages} requires the verified EXE and DAT beside it"
            );
            use std::io::Read;
            const MAX_MESSAGES_BYTES: u64 = 1024 * 1024;
            let mut bytes = Vec::new();
            hold_wrapper_file(&root, &messages)
                .with_context(|| format!("could not open retired uninstaller file {messages}"))?
                .take(MAX_MESSAGES_BYTES + 1)
                .read_to_end(&mut bytes)
                .with_context(|| format!("could not read retired uninstaller file {messages}"))?;
            ensure!(
                bytes.len() as u64 <= MAX_MESSAGES_BYTES
                    && bytes.starts_with(b"Inno Setup Messages ("),
                "retired uninstaller file {messages} does not contain recognized Inno messages"
            );
            // A failed cleanup must leave the pair that proves the MSG is ours.
            wrapper_files.insert(
                0,
                Executable {
                    path: messages,
                    sha256: files::digest_bytes(&bytes),
                    bytes: bytes.len() as u64,
                },
            );
        }
        Some(raw)
    };
    let inventory = (|| -> Result<_> {
        let digest = approved_removal_digest(pointer, owner)?;
        let raw = match owner.removal_inventory(None)? {
            Some(raw) => raw,
            None => legacy_removal_inventory(pointer, &owner.active.operation)?
                .context("the retired payload inventory is missing")?,
        };
        PayloadInventory::decode(&raw, digest)
    })()
    .with_context(|| {
        format!(
            "location_refused: the retired payload inventory for {} could not be verified",
            path.display()
        )
    })?;
    let allowed = inventory_folders(&inventory);
    if folders.iter().any(|name| !allowed.contains(name)) {
        return Ok(None);
    }
    let pinned = folders
        .iter()
        .map(|name| effects::program_files::open_folder(&root, name))
        .collect::<Result<Vec<_>>>()?;
    let (checked_files, checked_folders) = files::list_program(&path)?;
    ensure!(
        checked_files == files
            && checked_folders.len() == folders.len()
            && checked_folders.iter().all(|name| folders.contains(name)),
        "location_refused: the retired program entries changed during verification"
    );
    let identities = folders
        .into_iter()
        .zip(pinned.iter().map(OpenedDirectory::identity))
        .map(|(name, identity)| Ok((name, identity?)))
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(RetiredProgram {
        root,
        path,
        handoff,
        wrapper_files,
        uninstaller,
        folders: identities,
    }))
}

#[cfg(windows)]
fn is_missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|err| err.kind() == io::ErrorKind::NotFound)
}

pub(super) fn messages_name(handoff: &InnoHandoff) -> String {
    format!("{}.msg", handoff.uninstaller.path.trim_end_matches(".exe"))
}

/// Inno removes its EXE, DAT and optional messages file. Verify the remaining
/// files before releasing the native handoff, and retain the proof for retry.
#[cfg(windows)]
pub(super) fn preflight_removal(
    installed: &Installed,
    inventory: &PayloadInventory,
    inventory_sha256: Sha256Digest,
) -> Result<()> {
    let program = Path::new(&installed.record.locations.program);
    let root = OpenedDirectory::open(program)?;
    airk_ipc::endpoint::require_private_directory_handle(root.as_file())?;
    let image = InstallationImage {
        pointer: installed.pointer.clone(),
        record: installed.record.clone(),
    };
    let raw = retired_handoff(&root, &image)?.context("original Inno handoff is missing")?;
    let handoff = InnoHandoff::decode(&raw, &image)
        .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
    let messages = messages_name(&handoff);
    temporaries::retire(
        &root,
        program,
        inventory,
        inventory_sha256,
        &handoff.uninstaller,
    )?;
    let (present, directories, untrusted) = files::program_entries(program, true)?;
    let target = plan::program_file(program, &installed.record.executables.airkctl.path);
    let shortcuts = Setup::alias_home().map_or_else(
        |_| Vec::new(),
        |home| {
            shortcuts::verified_removal_files(&root, &home, &target, installed.record.install_id)
        },
    );
    let wrappers = [
        INVENTORY_FILE,
        RECORD_FILE,
        HANDOFF_FILE,
        plan::PATH_RECEIPT,
        handoff.uninstaller.path.as_str(),
        handoff.data.path.as_str(),
        messages.as_str(),
    ];
    let approved = inventory_folders(inventory);
    let mut unrecognized = present
        .iter()
        .filter(|name| {
            !inventory.files.contains_key(*name)
                && !wrappers.contains(&name.as_str())
                && !shortcuts.contains(name)
        })
        .chain(directories.iter().filter(|name| !approved.contains(name)))
        .map(|name| program.join(name))
        .chain(untrusted)
        .collect::<Vec<_>>();
    unrecognized.sort();
    ensure!(
        unrecognized.is_empty(),
        "removal_program_unverified: move these unrecognized entries out of the AIRK program folder before uninstalling:\n{}",
        unrecognized
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    );
    verify_removal_pair(
        &root,
        program,
        &handoff,
        present.contains(&messages),
        locked_data::verify_inno,
    )
}

#[cfg(windows)]
fn require_wrapper_files(
    root: &OpenedDirectory,
    custody: &OpenedDirectory,
    program: &Path,
    image: &InstallationImage,
    live_handoff: Option<&[u8]>,
    verify_locked_data: impl FnOnce(&std::fs::File, &InnoHandoff) -> Result<()>,
) -> Result<bool> {
    let remaining = files::list_files(program)?;
    let tracked: Vec<&str> = remaining
        .iter()
        .map(String::as_str)
        .filter(|name| *name != HANDOFF_FILE && *name != plan::PATH_RECEIPT)
        .collect();
    if tracked.is_empty() {
        return Ok(false);
    }
    let retained = private_record::read_private_at(custody, HANDOFF_FILE, MAX_HANDOFF_BYTES)?;
    let raw = live_handoff
        .or(retained.as_deref())
        .context("the original Inno handoff proof is missing")?;
    ensure!(
        retained.as_deref().is_none_or(|saved| saved == raw),
        "the retained Inno handoff changed"
    );
    let handoff = InnoHandoff::decode(raw, image)
        .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
    let data = handoff.data.path.as_str();
    let exe = handoff.uninstaller.path.as_str();
    let messages = messages_name(&handoff);
    let has_messages = tracked == [data, exe, messages.as_str()];
    ensure!(
        tracked == [data, exe] || has_messages,
        "the program location contains files that do not belong to the original Inno uninstaller"
    );
    verify_removal_pair(root, program, &handoff, has_messages, verify_locked_data)?;
    if retained.is_none() {
        private_record::write_private_at(custody, HANDOFF_FILE, raw, MAX_HANDOFF_BYTES, false)?;
        custody.sync_all()?;
    }
    Ok(true)
}

#[cfg(windows)]
fn verify_removal_pair(
    root: &OpenedDirectory,
    program: &Path,
    handoff: &InnoHandoff,
    has_messages: bool,
    verify_locked_data: impl FnOnce(&std::fs::File, &InnoHandoff) -> Result<()>,
) -> Result<()> {
    let messages = messages_name(handoff);
    let exe = handoff.uninstaller.path.as_str();
    let data = handoff.data.path.as_str();
    let _messages = has_messages
        .then(|| hold_removable_wrapper_file(root, program, &messages))
        .transpose()
        .context("inno_custody_unverified: unsafe uninstaller messages file")?;
    verify_wrapper_digest(
        hold_removable_wrapper_file(root, program, exe)?,
        &handoff.uninstaller,
    )?;
    let name = OsStr::new(data);
    match root.open_file(name) {
        Ok(file) => {
            require_wrapper_file(root, name, &file)?;
            verify_wrapper_digest(file, &handoff.data)?;
        }
        Err(error)
            if error.raw_os_error()
                == Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32) =>
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
                FILE_SHARE_WRITE, READ_CONTROL,
            };

            // The pinned program root retains every ancestor. A metadata-only
            // open can coexist with Inno's exclusive read/write data handle.
            let metadata = std::fs::OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(program.join(name))?;
            require_wrapper_file(root, name, &metadata)?;
            verify_locked_data(&metadata, handoff)?;
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

#[cfg(windows)]
fn hold_wrapper_file(root: &OpenedDirectory, name: &str) -> Result<std::fs::File> {
    let name = OsStr::new(name);
    let held = root.open_file(name)?;
    require_wrapper_file(root, name, &held)?;
    Ok(held)
}

#[cfg(windows)]
fn hold_removable_wrapper_file(
    root: &OpenedDirectory,
    program: &Path,
    name: &str,
) -> Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ,
    };

    let name = OsStr::new(name);
    airk_process::directory::validate_child_name(name)?;
    // Probe delete sharing while Abort is still possible. Do not mark the
    // file for deletion: Inno owns removal after its first phase exits.
    let held = std::fs::OpenOptions::new()
        .access_mode(DELETE | FILE_GENERIC_READ)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(program.join(name))
        .with_context(|| {
            format!(
                "could not open original wrapper file {}",
                name.to_string_lossy()
            )
        })?;
    require_wrapper_file(root, name, &held)?;
    Ok(held)
}

#[cfg(windows)]
fn require_wrapper_file(root: &OpenedDirectory, name: &OsStr, held: &std::fs::File) -> Result<()> {
    airk_ipc::endpoint::require_private_metadata_handle(held)?;
    root.require_default_stream(name, held)?;
    Ok(())
}

#[cfg(windows)]
fn verify_wrapper_digest(held: std::fs::File, expected: &Executable) -> Result<()> {
    ensure!(
        files::digest_open_file(held)? == (expected.sha256, expected.bytes),
        "inno_custody_unverified: finalized uninstaller files changed: {}",
        expected.path
    );
    Ok(())
}

#[cfg(windows)]
fn verify_wrapper_pair(
    root: &OpenedDirectory,
    handoff: &InnoHandoff,
    repairing: bool,
) -> Result<bool> {
    let mut uninstaller_present = false;
    for expected in [&handoff.uninstaller, &handoff.data] {
        let held = match hold_wrapper_file(root, &expected.path) {
            Ok(held) => held,
            Err(error) if repairing && is_missing(&error) => continue,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "inno_custody_unverified: could not verify {}",
                        expected.path
                    )
                });
            }
        };
        verify_wrapper_digest(held, expected)?;
        uninstaller_present |= expected.path == handoff.uninstaller.path;
    }
    Ok(uninstaller_present)
}

/// Complete native cleanup before Inno commits tracked removal. Inno 6.7.1
/// releases the launching uninstaller with success before usPostUninstall.
pub(super) fn finish_removal(request: &SetupRequest) -> Result<()> {
    #[cfg(windows)]
    {
        finish_removal_with(request, locked_data::verify_inno)
    }
    #[cfg(not(windows))]
    {
        finish_removal_with(request)
    }
}

pub(super) fn finish_removal_with(
    request: &SetupRequest,
    #[cfg(windows)] verify_locked_data: impl FnOnce(&std::fs::File, &InnoHandoff) -> Result<()>,
) -> Result<()> {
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
        let digest = approved_removal_digest(&pointer, &owner)?;
        let folder = request
            .operation
            .parent()
            .context("operation folder missing")?;
        let custody = OpenedDirectory::open(folder)?;
        let raw_inventory = private_record::read_private_at(
            &custody,
            INVENTORY_FILE,
            airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
        )?
        .context("the original uninstall inventory is missing")?;
        let inventory = PayloadInventory::decode(&raw_inventory, digest)?;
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
        owner.removal_inventory(Some(&raw_inventory))?;
        let program = Path::new(&operation.locations.program);
        let cleanup = (|| -> Result<()> {
            let Some(root) = owner.pinned_root("program")? else {
                return Ok(());
            };
            let image = retired_image(&owner)?;
            let handoff = retired_handoff(&root, image)?;
            for (name, sha, size) in
                plan::cleanup_candidates(&inventory, &image.record, digest, true)
            {
                let outcome = effects::program_files::remove(&root, &name, sha, size)
                    .with_context(|| format!("could not remove {name}"))?;
                ensure!(
                    outcome != effects::program_files::Removal::Changed,
                    "program file {name} changed"
                );
            }
            for directory in inventory_folders(&inventory) {
                if let Err(error) = effects::program_files::empty_folder(&root, &directory)
                    && !is_missing(&error)
                {
                    return Err(error).with_context(|| {
                        format!("could not remove program directory {directory}")
                    });
                }
            }
            let inno_remains = require_wrapper_files(
                &root,
                &custody,
                program,
                image,
                handoff.as_deref(),
                verify_locked_data,
            )?;
            let (remaining, directories) = files::list_program(program)?;
            let path_receipt_remains = remaining.iter().any(|name| name == plan::PATH_RECEIPT);
            ensure!(
                directories.is_empty(),
                "unverified directories remain in the program location"
            );
            if let Some(raw) = handoff {
                remove_handoff(&root, &raw)
                    .context("could not remove the original wrapper handoff")?;
            }
            drop(root);
            if let Err(error) = owner.remove_program_root(program)
                && !is_missing(&error)
                && !((inno_remains || path_receipt_remains)
                    && error
                        .downcast_ref::<io::Error>()
                        .is_some_and(|err| err.kind() == io::ErrorKind::DirectoryNotEmpty))
            {
                return Err(error).context("could not remove the original program root");
            }
            Ok(())
        })();
        let receipt_path = files_receipt_path(
            Path::new(&operation.locations.state),
            operation.operation_id,
        );
        const PRESERVED: &str = "settled program cleanup preserved this item: ";
        receipt
            .leftovers
            .retain(|item| !item.reason.starts_with(PRESERVED));
        if let Err(error) = &cleanup {
            predecessor_roster::retain_bounded(
                &mut receipt.leftovers,
                Leftover {
                    item: program.display().to_string(),
                    reason: bounded(format!("{PRESERVED}{error:#}")),
                    restarts_old_service: false,
                },
                Path::new(&receipt_path),
            );
        }
        if cleanup.is_ok()
            && !plan::purges(operation.kind, &operation.options)
            && let Some(notice) = removal_copies::prune(&pointer, &operation)?
        {
            predecessor_roster::retain_bounded(
                &mut receipt.leftovers,
                notice,
                Path::new(&receipt_path),
            );
        }
        let state = owner
            .pinned_root("state")?
            .context("retired setup state missing")?;
        files::write_receipt(&state, &receipt)?;
        leftovers::publish(folder, &receipt.leftovers, Path::new(&receipt_path))?;
        cleanup.context("inno_program_cleanup_incomplete: the original uninstall must be resumed")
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
        let uninstaller = write(&operation, &image)?;
        // Setup is finished. What cannot be cleaned up now is named by the uninstall.
        let _ = retire_temporaries(&operation, &uninstaller);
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
            |operation, image| write(operation, image).map(|_| ()),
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

pub(super) fn project_installed_locations(program: &Path, directory: &Path) -> Result<()> {
    #[cfg(not(windows))]
    {
        let _ = (program, directory);
        bail!("inno_custody_unverified: Windows-only installer identity")
    }
    #[cfg(windows)]
    {
        project_installed_locations_with(program, directory, |root, handoff| {
            let launcher = airk_process::client_owner::observe()?;
            verify_original_launcher(&launcher.windows_direct_launcher_image()?, handoff)?;
            verify_removal_pair(root, program, handoff, false, locked_data::verify_inno)?;
            ensure!(!launcher.exited(), "the original uninstaller has exited");
            Ok(())
        })
    }
}

#[cfg(windows)]
pub(super) fn verify_original_launcher(image: &Path, handoff: &InnoHandoff) -> Result<()> {
    ensure!(
        files::digest_file(image)? == (handoff.uninstaller.sha256, handoff.uninstaller.bytes),
        "inno_custody_unverified: the direct launcher is not the original uninstaller"
    );
    Ok(())
}

#[cfg(windows)]
pub(super) fn project_installed_locations_with(
    program: &Path,
    directory: &Path,
    verify_launcher: impl FnOnce(&OpenedDirectory, &InnoHandoff) -> Result<()>,
) -> Result<()> {
    let _lock = files::lock()?;
    let pointer_path = files::pointer_path()?;
    let Installed { pointer, record } =
        files::read_installation()?.context("the managed install record is missing")?;
    ensure!(
        record.installed_by.installer == Installer::Inno
            && program.canonicalize()? == Path::new(&record.locations.program).canonicalize()?,
        "inno_custody_unverified: the requested program is not the current Inno installation"
    );
    verify_existing(&pointer_path)?;
    let (image, digest) = own_image()?;
    ensure!(
        digest == record.executables.airk.sha256,
        "inno_custody_unverified: the original installed setup image is required"
    );
    verify_signature(&record.signing, &[&image])
        .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
    let installation = InstallationImage { pointer, record };
    let root = OpenedDirectory::open(program)?;
    let raw = retired_handoff(&root, &installation)?
        .context("inno_custody_unverified: finalized Inno handoff is required")?;
    let handoff = InnoHandoff::decode(&raw, &installation)
        .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
    let directory = OpenedDirectory::open(directory)?;
    airk_ipc::endpoint::require_private_directory_handle(directory.as_file())
        .context("installed location projection requires a private directory")?;
    verify_launcher(&root, &handoff)?;
    for (role, path) in plan::roles(&installation.record.locations) {
        let value = path.to_str().context("non-UTF-8 installed location")?;
        let name = format!("installed-location-{role}.txt");
        let bytes = format!("{value}\n");
        private_record::write_owner_at(
            &directory,
            &name,
            bytes.as_bytes(),
            airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
            false,
        )?;
    }
    directory.sync_all()?;
    Ok(())
}

pub(super) fn require_start_custody(image: &InstallationImage) -> Result<()> {
    check_custody(image, false)
}

pub(super) fn require_repair_custody(image: &InstallationImage) -> Result<()> {
    check_custody(image, true)
}

fn check_custody(image: &InstallationImage, repairing: bool) -> Result<()> {
    require_custody_with(image, repairing, |signing, paths| {
        verify_signature(signing, paths)
            .map(|_| ())
            .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))
    })
}

#[cfg(all(test, windows))]
fn require_start_custody_with(
    image: &InstallationImage,
    signature: impl Fn(&Signing, &[&Path]) -> Result<()>,
) -> Result<()> {
    require_custody_with(image, false, signature)
}

fn require_custody_with(
    image: &InstallationImage,
    repairing: bool,
    signature: impl Fn(&Signing, &[&Path]) -> Result<()>,
) -> Result<()> {
    if image.record.installed_by.installer != Installer::Inno {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use airk_installer::path_absence::PathProbe;

        let program = Path::new(&image.record.locations.program);
        if repairing && files::probe_installation_path(program)? == PathProbe::DefinitelyMissing {
            ensure!(
                transaction::has_settled_placement(&files::pointer_path()?, image)?,
                "installation_in_progress: finalized Inno custody is not sealed"
            );
            return Ok(());
        }
        let root = airk_process::directory::OpenedDirectory::open(program)?;
        let raw =
            airk_ipc::private_record::read_private_at(&root, HANDOFF_FILE, MAX_HANDOFF_BYTES)?;
        let Some(raw) = raw else {
            if repairing && transaction::has_settled_placement(&files::pointer_path()?, image)? {
                // Verify signature of any surviving Inno uninstaller executable so a
                // tampered present uninstaller is still refused.
                for entry in std::fs::read_dir(program)? {
                    let entry = entry?;
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else {
                        continue;
                    };
                    let lower = name.to_ascii_lowercase();
                    if lower.starts_with("unins") && lower.ends_with(".exe") {
                        let candidate = entry.path();
                        signature(&image.record.signing, &[candidate.as_path()]).map_err(
                            |error| anyhow::anyhow!("inno_custody_unverified: {error:#}"),
                        )?;
                    }
                }
                return Ok(());
            }
            bail!("installation_in_progress: finalized Inno custody is not sealed");
        };
        let handoff = InnoHandoff::decode(&raw, image)
            .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
        handoff
            .validate_for(image)
            .map_err(|error| anyhow::anyhow!("inno_custody_unverified: {}", error.code()))?;
        if verify_wrapper_pair(&root, &handoff, repairing)? {
            signature(
                &image.record.signing,
                &[program.join(&handoff.uninstaller.path).as_path()],
            )?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (signature, repairing);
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
fn retire_temporaries(operation: &SetupOperation, uninstaller: &Executable) -> Result<()> {
    let program = Path::new(&operation.locations.program);
    let digest = operation.payload_inventory_sha256;
    let inventory = files::read_inventory(&program.join(INVENTORY_FILE), digest)?;
    let root = OpenedDirectory::open(program)?;
    temporaries::retire(&root, program, &inventory, digest, uninstaller)
}

/// Seal the finished uninstaller and return its verified identity.
#[cfg(windows)]
fn write(operation: &SetupOperation, image: &InstallationImage) -> Result<Executable> {
    ensure!(
        image.record.installed_by.installer == Installer::Inno
            && image.record.installed_by.operation_id == operation.operation_id,
        "inno_seal_refused: original candidate identity differs"
    );
    let own = own_image()?;
    ensure!(
        own.1 == image.record.executables.airk.sha256 && image.record.version == setup_version(),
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
    let _exe = hold_wrapper_file(&root, name)?;
    let _dat = hold_wrapper_file(&root, &data)?;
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
    Ok(handoff.uninstaller)
}

#[cfg(all(test, windows))]
mod tests;

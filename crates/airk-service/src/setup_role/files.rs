// SPDX-License-Identifier: Apache-2.0
//! Setup's file adapters (`docs/split/contracts.md` §5): the operation file,
//! the payload inventory, the setup receipt, the install pointer and record,
//! and the installation lock. Every read is bounded and refuses links,
//! reparse points and hard-link aliases; owner-private files are checked with
//! the shared `airk-ipc` checks. Every write goes through a temporary file
//! and a rename; the pointer and receipt folders are owner-only.
use airk_core::{
    identity::Sha256Digest,
    install_record::{
        InstallPointer, InstallRecord, MAX_POINTER_BYTES, MAX_RECORD_BYTES,
        MAX_REPLACEMENT_NOTICE_BYTES, MAX_SETUP_OPERATION_BYTES, MAX_SETUP_RECEIPT_BYTES,
        RECORD_FILE, REPLACEMENT_NOTICE_FILE, ReplacementNotice, SetupReceipt, canonical,
    },
};
use airk_ipc::private_record::{self, PrivateLock};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// `airk-service-payload/1`: the complete placed payload, written by the
/// packaging script beside the platform installer's files. Its SHA-256 is
/// pinned by the owner-private operation (`payload_inventory_sha256`).
use airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES;
const MAX_LISTED_ENTRIES: usize = 8192;
const POINTER_FILE: &str = "current.json";
const LOCK_FILE: &str = "install.lock";

pub(crate) use airk_core::install_record::payload_inventory::PayloadInventory;

/// The current installation as the pointer names it.
pub(crate) struct Installed {
    pub pointer: InstallPointer,
    pub record: InstallRecord,
}

pub(crate) fn digest_bytes(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

/// SHA-256 and size of a regular, unlinked file.
pub(crate) fn digest_file(path: &Path) -> Result<(Sha256Digest, u64)> {
    private_record::require_regular_unlinked(path)
        .with_context(|| format!("{} is not a regular file", path.display()))?;
    let parent = airk_process::directory::OpenedDirectory::open(
        path.parent().context("payload parent missing")?,
    )?;
    let file = parent.open_file(path.file_name().context("payload filename missing")?)?;
    #[cfg(windows)]
    airk_process::directory::require_default_stream(path, &file)?;
    digest_open_file(file)
}

pub(super) fn digest_open_file(mut file: std::fs::File) -> Result<(Sha256Digest, u64)> {
    let mut hash = Sha256::new();
    let bytes = std::io::copy(&mut file, &mut hash)?;
    Ok((Sha256Digest::from_bytes(hash.finalize().into()), bytes))
}

/// A regular, unlinked file read within `limit` bytes; `owner_private`
/// additionally requires the owner-private descriptor or mode.
pub(crate) fn read_bounded(path: &Path, limit: usize, owner_private: bool) -> Result<Vec<u8>> {
    private_record::require_regular_unlinked(path)
        .with_context(|| format!("{} is not a regular file", path.display()))?;
    if owner_private {
        airk_ipc::endpoint::require_owner_private(path)
            .with_context(|| format!("{} is not owner-private", path.display()))?;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= limit,
        "{} exceeds {limit} bytes",
        path.display()
    );
    Ok(bytes)
}

/// The owner-private operation bytes (§5.5); decoded by the caller with its clock.
pub(crate) fn read_operation(path: &Path) -> Result<Vec<u8>> {
    if let Some(folder) = path.parent() {
        no_links(folder)?;
    }
    read_bounded(path, MAX_SETUP_OPERATION_BYTES, true)
        .context("setup_operation_refused: the operation file is not an owner-private regular file")
}

/// Read and validate the payload inventory whose digest the operation pins.
pub(crate) fn read_inventory(path: &Path, expected: Sha256Digest) -> Result<PayloadInventory> {
    let bytes = read_bounded(path, MAX_INVENTORY_BYTES, false)?;
    ensure!(
        digest_bytes(&bytes) == expected,
        "payload_inventory_mismatch: {} differs from the operation's payload inventory",
        path.display()
    );
    PayloadInventory::decode(&bytes, expected)
}

/// `<state>/setup`: the owner-only receipt folder.
fn receipt_folder(state: &Path) -> PathBuf {
    state.join("setup")
}

fn receipt_name(receipt_operation: &impl std::fmt::Display) -> String {
    format!("{receipt_operation}.json")
}

/// The receipt of `operation_id`, when one was written.
pub(crate) fn read_receipt(
    state: &Path,
    operation_id: &impl std::fmt::Display,
) -> Result<Option<SetupReceipt>> {
    let folder = receipt_folder(state);
    if std::fs::symlink_metadata(&folder).is_err() {
        return Ok(None);
    }
    let Some(bytes) = private_record::read_private_at(
        &airk_process::directory::OpenedDirectory::open(&folder)?,
        &receipt_name(operation_id),
        MAX_SETUP_RECEIPT_BYTES,
    )?
    else {
        return Ok(None);
    };
    SetupReceipt::decode(&bytes)
        .map(Some)
        .map_err(|refusal| anyhow::anyhow!("setup_receipt_invalid: {}", refusal.code()))
}

/// Durably replace the receipt.
pub(crate) fn write_receipt(
    state: &airk_process::directory::OpenedDirectory,
    receipt: &SetupReceipt,
) -> Result<()> {
    let setup = match state.open_child(std::ffi::OsStr::new("setup")) {
        Ok(pin) => pin,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            airk_ipc::endpoint::create_root_at(state, std::ffi::OsStr::new("setup"))?
        }
        Err(error) => return Err(error.into()),
    };
    // A resumed receipt may contain HTTPS-era steps. Keep the predecessor
    // history readable while writing only current phases to the active receipt.
    let mut current;
    let receipt = if receipt
        .steps
        .iter()
        .any(|step| step.phase.is_legacy_trust())
    {
        current = receipt.clone();
        current.steps.retain(|step| !step.phase.is_legacy_trust());
        &current
    } else {
        receipt
    };
    private_record::write_private_at(
        &setup,
        &receipt_name(&receipt.operation_id),
        &canonical(receipt),
        MAX_SETUP_RECEIPT_BYTES,
        true,
    )
}

/// The fixed per-user pointer path (§5.2).
pub(crate) fn pointer_path() -> Result<PathBuf> {
    #[cfg(all(test, windows))]
    if let Some(pointer) = super::in_place_journey::pointer() {
        return Ok(pointer);
    }
    #[cfg(all(test, unix))]
    if let Some(pointer) = super::unix_removal_journey::pointer() {
        return Ok(pointer);
    }
    airk_process::user_folders::install_pointer()
}

fn pointer_folder() -> Result<PathBuf> {
    Ok(pointer_path()?
        .parent()
        .context("install pointer folder")?
        .to_path_buf())
}

/// The installation lock beside the pointer: one setup operation per user
/// at a time, whatever locations it chose (§5.6 phase 1).
pub(crate) fn lock() -> Result<PrivateLock> {
    lock_until(contention_deadline())
}

/// The one time budget for another setup to finish. A run that needs both the
/// wrapper lease and the installation lock spends it once.
const CONTENTION: Duration = Duration::from_secs(5);

pub(super) fn contention_deadline() -> Instant {
    Instant::now() + CONTENTION
}

/// The budget of a native step below an outer installer, which began it and
/// passes its end in Unix milliseconds. After that the step does not wait. A
/// changed computer clock cannot give more than one whole budget.
pub(super) fn remaining_deadline(until: Option<u64>, now: u64) -> Instant {
    let left = until.map_or(CONTENTION, |until| {
        Duration::from_millis(until.saturating_sub(now)).min(CONTENTION)
    });
    Instant::now() + left
}

pub(super) fn lock_until(deadline: Instant) -> Result<PrivateLock> {
    let folder = pointer_folder()?;
    airk_ipc::endpoint::prepare_root(&folder)?;
    setup_lock(&folder, deadline, std::thread::sleep)
}

fn setup_lock(
    folder: &Path,
    deadline: Instant,
    pause: impl FnMut(Duration),
) -> Result<PrivateLock> {
    wait_for_lock(deadline, pause, || {
        private_record::lock(
            folder,
            LOCK_FILE,
            "installation_in_progress: another AIRK Service setup or uninstall is running for this user",
        )
    })
}

/// Retry a held lock until `deadline`. Any other failure returns at once.
pub(super) fn wait_for_lock(
    deadline: Instant,
    mut pause: impl FnMut(Duration),
    mut attempt: impl FnMut() -> Result<PrivateLock>,
) -> Result<PrivateLock> {
    loop {
        match attempt() {
            Err(error)
                if matches!(
                    error.downcast_ref::<std::fs::TryLockError>(),
                    Some(std::fs::TryLockError::WouldBlock)
                ) && Instant::now() < deadline =>
            {
                pause(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

/// The installation the pointer names, verified as the `airk` reader
/// verifies it (pointer, record and their relation); executables are not
/// hashed here. `None` when no pointer exists.
pub(crate) fn read_installation() -> Result<Option<Installed>> {
    read_installation_at_pointer(&pointer_path()?, false)
}

pub(super) fn read_pointer_at(path: &Path) -> Result<Option<InstallPointer>> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    let folder = path.parent().context("install pointer parent")?;
    let bytes = private_record::read_private(folder, POINTER_FILE, MAX_POINTER_BYTES)?
        .context("install pointer disappeared")?;
    let pointer = InstallPointer::decode(&bytes)
        .map_err(|refusal| anyhow::anyhow!("installation_unverified: {}", refusal.code()))?;
    Ok(Some(pointer))
}

pub(super) fn read_record_for_pointer(
    pointer: &InstallPointer,
    detect_predecessor: bool,
) -> Result<InstallRecord> {
    read_record(pointer, detect_predecessor)
}

fn format_drive_disconnected(path: &Path, drive: &str) -> String {
    format!(
        "installation_drive_disconnected: AIRK cannot check {} because drive {drive} is not connected. Reconnect {drive} and run Setup again. If {drive} no longer exists, remove the leftover AIRK install pointer at {} (and the Windows uninstall entry if present) and run Setup again.",
        super::display_path(path),
        pointer_path()
            .map(|p| super::display_path(&p))
            .unwrap_or_else(|_| "current.json".into())
    )
}

fn format_folder_unreadable(path: &Path, detail: &str) -> String {
    format!(
        "installation_folder_unreadable: AIRK cannot inspect {} ({detail}). Fix permissions or remove any symbolic link or junction on that path and run Setup again.",
        super::display_path(path)
    )
}

pub(super) fn probe_installation_path(
    path: &Path,
) -> Result<airk_installer::path_absence::PathProbe> {
    use airk_installer::path_absence::{PathProbe, probe_path};
    let probe = probe_path(path);
    match &probe {
        PathProbe::DriveDisconnected { drive } => {
            bail!("{}", format_drive_disconnected(path, drive))
        }
        PathProbe::Unreadable { detail } => bail!("{}", format_folder_unreadable(path, detail)),
        PathProbe::Present | PathProbe::DefinitelyMissing => Ok(probe),
    }
}

pub(super) fn read_installation_at_pointer(
    path: &Path,
    detect_predecessor: bool,
) -> Result<Option<Installed>> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    let folder = path.parent().context("install pointer parent")?;
    let bytes = private_record::read_private(folder, POINTER_FILE, MAX_POINTER_BYTES)?
        .context("install pointer disappeared")?;
    let pointer = InstallPointer::decode(&bytes)
        .map_err(|refusal| anyhow::anyhow!("installation_unverified: {}", refusal.code()))?;
    let record = read_record(&pointer, detect_predecessor)?;
    Ok(Some(Installed { pointer, record }))
}

fn read_record(pointer: &InstallPointer, detect_predecessor: bool) -> Result<InstallRecord> {
    let program = PathBuf::from(&pointer.program);
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(root) = airk_process::user_folders::i4_fixture_root() {
        ensure!(
            program == root.join("program"),
            "fixture install record is outside the fixture program directory"
        );
    }
    no_links(&program)?;
    let bytes = read_bounded(&program.join(&pointer.record), MAX_RECORD_BYTES, true)?;
    let record = InstallRecord::decode(&bytes, pointer).or_else(|refusal| {
        if detect_predecessor && refusal == airk_core::install_record::Refusal::UnknownSchema {
            InstallRecord::decode_predecessor(&bytes, pointer)
        } else {
            Err(refusal)
        }
    });
    let record =
        record.map_err(|refusal| anyhow::anyhow!(
            "installation_unverified: {}. Use the original AIRK uninstaller or preserve the installation files for support.",
            refusal.code()
        ))?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        fixture.require_record(&record)?;
    }
    Ok(record)
}

/// Write the pointer last, atomically (temporary file, rename, folder sync).
pub(crate) fn write_pointer(
    authority: &airk_process::directory::OpenedDirectory,
    pointer: &InstallPointer,
) -> Result<()> {
    private_record::write_private_at(
        authority,
        POINTER_FILE,
        &canonical(pointer),
        MAX_POINTER_BYTES,
        true,
    )
}

/// Announce that setup replaces or removes the installed files (I4
/// `ReplacementNotice`): editor windows release the installed `airk`.
pub(crate) fn write_replacement_notice(notice: &ReplacementNotice) -> Result<()> {
    let folder = pointer_folder()?;
    airk_ipc::endpoint::prepare_root(&folder)?;
    private_record::write_private_at(
        &airk_process::directory::OpenedDirectory::open(&folder)?,
        REPLACEMENT_NOTICE_FILE,
        &canonical(notice),
        MAX_REPLACEMENT_NOTICE_BYTES,
        true,
    )
}

/// Withdraw the exact operation's notice without removing another owner's notice.
pub(crate) fn withdraw_replacement_notice(
    operation_id: airk_core::identity::Incarnation,
) -> Result<()> {
    let folder = pointer_folder()?;
    let authority = airk_process::directory::OpenedDirectory::open(&folder)?;
    if let Some(raw) = private_record::read_private_at(
        &authority,
        REPLACEMENT_NOTICE_FILE,
        MAX_REPLACEMENT_NOTICE_BYTES,
    )? {
        let notice: ReplacementNotice = serde_json::from_slice(&raw)?;
        if notice.operation_id == operation_id {
            private_record::remove_private_at(&authority, REPLACEMENT_NOTICE_FILE, &raw)?;
        }
    }
    Ok(())
}

/// Withdraw the notice; `false` when none existed.
pub(crate) fn remove_replacement_notice() -> Result<bool> {
    let path = pointer_folder()?.join(REPLACEMENT_NOTICE_FILE);
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
        Ok(_) => {
            private_record::private_file(&path)?;
            std::fs::remove_file(&path)?;
            Ok(true)
        }
    }
}

/// Remove the pointer; `false` when none existed.
pub(crate) fn remove_pointer(
    authority: &airk_process::directory::OpenedDirectory,
    pointer: &InstallPointer,
) -> Result<bool> {
    private_record::remove_private_at(authority, POINTER_FILE, &canonical(pointer))
}

/// Write the record into the program folder; returns its canonical bytes.
pub(crate) fn write_record(
    program: &airk_process::directory::OpenedDirectory,
    record: &InstallRecord,
) -> Result<Vec<u8>> {
    let bytes = canonical(record);
    ensure!(
        bytes.len() <= MAX_RECORD_BYTES,
        "install record exceeds its bound"
    );
    private_record::write_owner_at(program, RECORD_FILE, &bytes, MAX_RECORD_BYTES, true)?;
    Ok(bytes)
}

/// Read back the record bytes written into `program` (owner-private).
pub(crate) fn record_bytes(program: &Path) -> Result<Vec<u8>> {
    read_bounded(&program.join(RECORD_FILE), MAX_RECORD_BYTES, true)
}

/// Remove the record; `false` when none existed.
pub(crate) fn remove_record(
    program: &airk_process::directory::OpenedDirectory,
    record: &InstallRecord,
) -> Result<bool> {
    private_record::remove_private_at(program, RECORD_FILE, &canonical(record))
}

/// An owner-private file in a folder that is not itself owner-only (the
/// program folder, the operation folder): temporary sibling, mode 0600 on
/// Unix, rename over the target, then the owner-private check.
pub(crate) fn write_owner_file(folder: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let root = airk_process::directory::OpenedDirectory::open(folder)?;
    airk_ipc::private_record::write_owner_at(&root, name, bytes, bytes.len(), true)
}

/// The record's data and cache folders exist and are private to this user
/// (created owner-only when missing, as the state folder is). The index setup
/// review needs the data folder; a fresh install and a reinstall after
/// "delete data" have neither.
pub(crate) fn prepare_locations(locations: &airk_core::install_record::Locations) -> Result<()> {
    for location in [&locations.data, &locations.cache] {
        let path = Path::new(location);
        // An existing folder passed the preflight's rule (`owned_folder`,
        // which accepts SYSTEM and Administrators); hold it to that same rule
        // here, never a stricter one, so placement cannot fail after review.
        let checked = if std::fs::symlink_metadata(path).is_ok() {
            owned_folder(path)
        } else {
            airk_ipc::endpoint::prepare_root(path)
        };
        checked.with_context(|| format!("location_unavailable: {location}"))?;
    }
    Ok(())
}

/// No existing component of `path` is a link or reparse point (Unix: links
/// owned by root, such as macOS `/var`, are host aliases and allowed).
pub(crate) fn no_links(path: &Path) -> Result<()> {
    for ancestor in path.ancestors().filter(|part| !part.as_os_str().is_empty()) {
        let Ok(metadata) = std::fs::symlink_metadata(ancestor) else {
            continue;
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0 && !metadata.file_type().is_symlink(),
                "{} is a link or reparse point",
                ancestor.display()
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(
                !metadata.file_type().is_symlink() || metadata.uid() == 0,
                "{} is a link",
                ancestor.display()
            );
        }
    }
    Ok(())
}

/// An existing location folder, which the I4 readers check as private
/// (Windows: owner matches the token user or default owner, with allowed ACEs
/// limited to the user, SYSTEM and Administrators; Unix: uid and no group/other
/// write). Machine-wide folders fail this check (U39).
pub(crate) fn owned_folder(path: &Path) -> Result<()> {
    no_links(path)?;
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(metadata.is_dir(), "{} is not a folder", path.display());
    #[cfg(windows)]
    airk_ipc::endpoint::require_owner_private(path).with_context(|| {
        format!(
            "{} exists and is not private to this user; choose a folder that does not exist yet (AIRK creates its folders private)",
            path.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: geteuid takes no pointers and has no failure mode.
        let uid = unsafe { libc::geteuid() };
        ensure!(
            metadata.uid() == uid && metadata.permissions().mode() & 0o022 == 0,
            "{} is not owned by this user or is writable by others",
            path.display()
        );
    }
    Ok(())
}

/// The nearest existing parent of a location that does not exist yet: a
/// folder no other account can change (U39 "not writable by others"). On
/// Windows read-only grants to other accounts are accepted
/// (`require_not_writable_by_others`), because AIRK creates the location
/// below it owner-only; Unix keeps the `owned_folder` rule.
pub(crate) fn safe_parent(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        no_links(path)?;
        let metadata = std::fs::symlink_metadata(path)?;
        ensure!(metadata.is_dir(), "{} is not a folder", path.display());
        airk_ipc::endpoint::require_not_writable_by_others(path)
            .with_context(|| format!("{} cannot hold AIRK folders", path.display()))
    }
    #[cfg(unix)]
    owned_folder(path)
}

/// The nearest existing ancestor of `path` (the path itself when it exists).
pub(crate) fn existing_ancestor(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|part| std::fs::symlink_metadata(part).is_ok())
        .map(Path::to_path_buf)
}

/// Fresh Unix placement may reuse the directories left by a purge. The
/// caller checked the root. Treat an incomplete walk like occupied space.
#[cfg(unix)]
pub(super) fn reusable_unix_program(folder: &Path, inventory: &PayloadInventory) -> bool {
    let Ok((files, directories)) = list_program(folder) else {
        return false;
    };
    files.is_empty()
        && directories.iter().all(|relative| {
            // A directory at a file destination would change where mv places it.
            !inventory.files.contains_key(relative)
                && !matches!(
                    relative.as_str(),
                    super::INVENTORY_FILE | RECORD_FILE | "airkctl-link-owner.txt"
                )
                && owned_folder(&folder.join(relative)).is_ok()
        })
}

/// Every file below `folder`, relative and `/`-separated; links refused.
pub(crate) fn list_files(folder: &Path) -> Result<Vec<String>> {
    Ok(list_program(folder)?.0)
}

pub(super) fn list_program(folder: &Path) -> Result<(Vec<String>, Vec<String>)> {
    let (files, directories, _) = program_entries(folder, false)?;
    Ok((files, directories))
}

pub(super) fn program_entries(
    folder: &Path,
    report_untrusted: bool,
) -> Result<(Vec<String>, Vec<String>, Vec<PathBuf>)> {
    struct Entries {
        files: Vec<String>,
        directories: Vec<String>,
        untrusted: Vec<PathBuf>,
    }
    fn visit(
        folder: &Path,
        prefix: &str,
        found: &mut Entries,
        budget: &mut usize,
        report_untrusted: bool,
    ) -> Result<()> {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            *budget = budget
                .checked_sub(1)
                .context("program folder holds too many entries")?;
            let path = entry.path();
            let Ok(name) = entry.file_name().into_string() else {
                if report_untrusted {
                    found.untrusted.push(path);
                    continue;
                }
                bail!("non-UTF-8 name in {}", folder.display());
            };
            let relative = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let metadata = std::fs::symlink_metadata(&path)?;
            #[cfg(windows)]
            let reparse = {
                use std::os::windows::fs::MetadataExt;
                metadata.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let reparse = false;
            if reparse || metadata.file_type().is_symlink() {
                if report_untrusted {
                    found.untrusted.push(path);
                    continue;
                }
                let kind = if reparse { "reparse point" } else { "link" };
                bail!("{} is a {kind}", path.display());
            }
            if metadata.is_dir() {
                visit(&path, &relative, found, budget, report_untrusted)?;
                found.directories.push(relative);
            } else if metadata.is_file() || !report_untrusted {
                found.files.push(relative);
            } else {
                found.untrusted.push(path);
            }
        }
        Ok(())
    }
    let mut found = Entries {
        files: Vec::new(),
        directories: Vec::new(),
        untrusted: Vec::new(),
    };
    let mut budget = MAX_LISTED_ENTRIES;
    visit(folder, "", &mut found, &mut budget, report_untrusted)?;
    found.files.sort();
    Ok((found.files, found.directories, found.untrusted))
}

/// Whether a non-empty `folder` was evidently made by AIRK for `role`
/// (`plan::recognizably_airk`), from bounded top-level names and, for data,
/// the names inside its `airk` folder. Links and reparse points never count.
pub(crate) fn recognizably_airk(role: &str, folder: &Path) -> Result<bool> {
    fn names(folder: &Path) -> Result<Vec<String>> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(folder)? {
            ensure!(
                found.len() < 256,
                "folder holds too many entries to classify"
            );
            found.push(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(found)
    }
    let metadata = std::fs::symlink_metadata(folder)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Ok(false);
        }
    }
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Ok(false);
    }
    let top = names(folder)?;
    let child = folder.join("airk");
    let airk_child = match std::fs::symlink_metadata(&child) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => names(&child)?,
        _ => Vec::new(),
    };
    Ok(super::plan::recognizably_airk(role, &top, &airk_child))
}

/// A full removal retains its private diagnostics. A fresh service never reads
/// this directory as catalog state. Linked or non-directory entries refuse.
pub(super) fn setup_receipts_only(folder: &Path) -> Result<bool> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name() != std::ffi::OsStr::new("setup") {
            return Ok(false);
        }
        let path = entry.path();
        no_links(&path)?;
        owned_folder(&path)?;
    }
    Ok(true)
}

/// Rename `folder` to an unused sibling `<name>.previous-<UTC date-time>`
/// and return the new path. Nothing is copied or deleted.
pub(crate) fn set_aside(folder: &Path, now_unix_ms: u64) -> Result<PathBuf> {
    let name = folder
        .file_name()
        .and_then(|name| name.to_str())
        .context("folder name missing")?;
    let parent = folder.parent().context("folder parent missing")?;
    let at = time::OffsetDateTime::from_unix_timestamp(i64::try_from(now_unix_ms / 1000)?)?;
    let stamp = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second()
    );
    for attempt in 0..100u32 {
        let target = parent.join(if attempt == 0 {
            format!("{name}.previous-{stamp}")
        } else {
            format!("{name}.previous-{stamp}-{attempt}")
        });
        if std::fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        std::fs::rename(folder, &target).with_context(|| {
            format!(
                "location_refused: the earlier AIRK folder {} could not be set aside (is an AIRK service or another program still using it?)",
                folder.display()
            )
        })?;
        return Ok(target);
    }
    bail!(
        "location_refused: no free name to set aside {}",
        folder.display()
    )
}

/// Whether `folder` is absent or an empty folder.
pub(crate) fn absent_or_empty(folder: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
        Ok(metadata) if metadata.is_dir() => Ok(std::fs::read_dir(folder)?.next().is_none()),
        Ok(_) => Ok(false),
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    #[test]
    fn wrapper_setup_waits_for_a_brief_install_lock() -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let root = temp.path().canonicalize()?.join("install-pointer");
        airk_ipc::endpoint::prepare_root(&root)?;
        let mut held = Some(private_record::lock(
            &root,
            LOCK_FILE,
            "fixture holds setup",
        )?);
        let mut pauses = 0;
        let lock = setup_lock(&root, contention_deadline(), |_| {
            pauses += 1;
            drop(held.take());
        })?;
        assert_eq!(pauses, 1);
        drop(lock);
        Ok(())
    }

    #[test]
    fn a_step_after_the_wrappers_budget_does_not_wait_for_a_held_lock() -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let root = temp.path().canonicalize()?.join("install-pointer");
        airk_ipc::endpoint::prepare_root(&root)?;
        let held = private_record::lock(&root, LOCK_FILE, "fixture holds setup")?;
        let refused = setup_lock(&root, remaining_deadline(Some(9_000), 9_000), |_| {
            panic!("the wrapper has already waited")
        })
        .err()
        .context("a held lock was taken")?;
        assert!(
            refused
                .to_string()
                .starts_with("installation_in_progress: ")
        );
        // Some of the budget is left, so the step waits for that long only.
        let mut held = Some(held);
        setup_lock(&root, remaining_deadline(Some(12_000), 9_000), |_| {
            drop(held.take());
        })?;
        let latest = Instant::now() + CONTENTION;
        assert!(remaining_deadline(Some(12_000), 9_000) < latest);
        assert!(remaining_deadline(Some(900_000), 9_000) <= Instant::now() + CONTENTION);
        Ok(())
    }
}

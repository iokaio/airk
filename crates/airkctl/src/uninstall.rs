// SPDX-License-Identifier: Apache-2.0
//! `airk service uninstall` (U20; `docs/split/contracts.md` §3.10.5): a
//! thin launcher. It writes one owner-private `airk-setup-operation/1` file
//! in a fresh owner-only folder, starts the verified installed `airk` as the
//! private `setup` role and exits, so no open `airk` holds the installed
//! files. Setup owns all removal logic and records it in its receipt.
use crate::contract::{ErrorLine, ExitClass};
use crate::install::{FileRefusal, Verified};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::{
        Acknowledgements, IndexDeletion, MAX_SETUP_OPERATION_LIFETIME_MS, OperationKind,
        SETUP_OPERATION_SCHEMA, SetupOperation, SetupOptions, Signing, canonical,
        payload_inventory::PayloadInventory, setup_recovery::InstallationImage,
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
mod custody;
mod damage;
mod own_folder;
pub(crate) mod recovery_child;
use own_folder::{Kept, OwnFolder};

/// The payload inventory setup verifies against (setup_role CONTRACT.md).
const INVENTORY_FILE: &str = "payload-inventory.json";
const ORIGINAL_REQUEST_FILE: &str = "operation-request.json";
const OPERATION_FILE: &str = "operation.json";
const RECOVERY_PROGRAM: &str = "recovery-program";
/// Where Setup writes why it refused.
const REFUSAL_FILE: &str = "error.txt";

fn failed(message: impl Into<String>) -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "uninstall_not_started",
        false,
        &message.into(),
    )
}

/// The start of every refusal that comes before Setup admits the removal.
const NOTHING_REMOVED: &str = "AIRK was not removed and nothing was changed.";

/// A refusal before admission, in the words of its cause.
fn unstarted(reason: &str) -> ErrorLine {
    failed(format!("{NOTHING_REMOVED} {}", sentence(reason)))
}

/// Setup proved that this removal did not begin.
fn removal_not_started(message: &str) -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "removal_not_started",
        false,
        &sentence(message),
    )
}

fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.into()
    } else {
        format!("{text}.")
    }
}

/// An uninstall whose installation could not be verified. When a program file
/// is the reason, the refusal names it and says how to repair AIRK first.
pub(crate) fn explain_unverified(line: ErrorLine) -> ErrorLine {
    if line.class != ExitClass::InstallationUnverified {
        return line;
    }
    let damage = crate::install::pointer_path()
        .ok()
        .and_then(|pointer| damage::of_unverified(&pointer));
    let message = damage.map_or_else(
        || format!("{NOTHING_REMOVED} {}", sentence(&line.message)),
        |damage| damage.message(),
    );
    ErrorLine::new(line.class, &line.code, line.retryable, &message)
}

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

/// SHA-256 of a regular file that is not a link.
fn file_digest(path: &Path) -> Result<Sha256Digest, ErrorLine> {
    read_digest(path, |file| file).map_err(|refusal| failed(refusal.message))
}

/// As [`file_digest`], with the system's error when the file could not be
/// read. `content` is what is read of the opened and checked file.
fn read_digest<R: std::io::Read>(
    path: &Path,
    content: impl FnOnce(std::fs::File) -> R,
) -> Result<Sha256Digest, FileRefusal> {
    let named = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    airk_ipc::private_record::require_regular_unlinked(path)
        .map_err(|error| FileRefusal::check(format!("{}: {error:#}", path.display()), error))?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| FileRefusal::system(named(&error), error))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(FileRefusal::invalid(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    let file =
        std::fs::File::open(path).map_err(|error| FileRefusal::system(named(&error), error))?;
    #[cfg(windows)]
    airk_process::directory::require_default_stream(path, &file)
        .map_err(|error| FileRefusal::invalid(named(&error)))?;
    let mut hash = Sha256::new();
    std::io::copy(&mut content(file), &mut hash)
        .map_err(|error| FileRefusal::system(error.to_string(), error))?;
    Ok(Sha256Digest::from_bytes(hash.finalize().into()))
}

/// The operation an uninstall hands to setup (pure; tested).
pub fn operation(
    verified: &Verified,
    operation_id: Incarnation,
    payload_inventory_sha256: Sha256Digest,
    now: u64,
    delete_indexes: IndexDeletion,
) -> SetupOperation {
    SetupOperation {
        schema: SETUP_OPERATION_SCHEMA.into(),
        operation_id,
        kind: OperationKind::Uninstall,
        created_unix_ms: now,
        expires_unix_ms: now + MAX_SETUP_OPERATION_LIFETIME_MS,
        requested_by: "airkctl".into(),
        acknowledgements: Acknowledgements {
            predecessor_removal: false,
            index_reset: delete_indexes == IndexDeletion::Purge,
        },
        locations: verified.record.locations.clone(),
        payload_inventory_sha256,
        options: SetupOptions {
            login_startup: false,
            trust: None,
            start: false,
            delete_indexes,
            skip_path_alias_check: false,
        },
    }
}

/// The public result plus private cleanup custody for a completed native removal.
pub struct UninstallResult {
    pub value: Value,
    #[cfg(unix)]
    image: PathBuf,
    #[cfg(unix)]
    image_sha256: Sha256Digest,
    #[cfg(unix)]
    request: PathBuf,
}

impl UninstallResult {
    pub(crate) fn new(
        value: Value,
        _image: &Path,
        _image_sha256: Sha256Digest,
        _request: &Path,
    ) -> Self {
        Self {
            value,
            #[cfg(unix)]
            image: _image.to_owned(),
            #[cfg(unix)]
            image_sha256: _image_sha256,
            #[cfg(unix)]
            request: _request.to_owned(),
        }
    }

    #[cfg(unix)]
    pub(crate) fn retire(&self, diagnostics: &mut dyn std::io::Write) {
        use std::io::{Read, Seek, SeekFrom};
        use std::time::Duration;

        // Setup consumes the admission file when it settles the operation.
        let request = self.request.with_file_name(ORIGINAL_REQUEST_FILE);
        let cleanup = (|| -> anyhow::Result<()> {
            let observed =
                file_digest(&self.image).map_err(|line| anyhow::anyhow!("{}", line.message))?;
            anyhow::ensure!(
                observed == self.image_sha256,
                "the saved setup program changed"
            );
            // A child still finishing after our deadline must not keep the
            // caller's stdout or stderr pipe open.
            let mut log = tempfile::tempfile()?;
            let mut child =
                recovery_child::retire_finished_setup(&self.image, &request, log.try_clone()?)
                    .map_err(|line| anyhow::anyhow!("{}", line.message))?;
            let Some(status) = child.wait_for_cleanup(Duration::from_secs(30))? else {
                let _ = writeln!(
                    diagnostics,
                    "AIRK removal finished. Setup is still cleaning up its saved files."
                );
                return Ok(());
            };
            log.seek(SeekFrom::Start(0))?;
            std::io::copy(&mut log.take(8 * 1024 * 1024), diagnostics)?;
            anyhow::ensure!(status.success(), "setup cleanup exited with {status}");
            Ok(())
        })();
        if let Err(error) = cleanup {
            let _ = writeln!(
                diagnostics,
                "AIRK finished removing the installation and kept setup files at {}. {error:#}",
                request.parent().unwrap_or_else(|| Path::new(".")).display()
            );
        }
    }
}

enum RemovalProcess {
    #[cfg(windows)]
    Dispatched(u32),
    #[cfg(unix)]
    Native(recovery_child::RecoveryChild),
}

impl RemovalProcess {
    fn finish(
        self,
        _operation: &SetupOperation,
        _request: &Path,
        _receipt: &Path,
    ) -> Result<u32, ErrorLine> {
        match self {
            #[cfg(windows)]
            Self::Dispatched(id) => Ok(id),
            #[cfg(unix)]
            Self::Native(mut child) => {
                let process = child.id();
                let status = child
                    .wait_for_result()
                    .map_err(|line| recovery_unknown(line, _request))?;
                if !status.success() {
                    let details = _request.parent().and_then(|folder| {
                        airk_ipc::private_record::read_private(folder, "error.txt", 16 * 1024)
                            .ok()
                            .flatten()
                            .and_then(|text| String::from_utf8(text).ok())
                    });
                    // Setup released this removal again, so nothing can be resumed.
                    // A killed process may have left the message of an earlier run.
                    if status.code().is_some()
                        && let Some(detail) = details
                            .as_deref()
                            .and_then(|text| text.strip_prefix("removal_not_started: "))
                    {
                        return Err(removal_not_started(&format!(
                            "AIRK was not removed. {}",
                            detail.trim()
                        )));
                    }
                    let message = details.filter(|text| !text.trim().is_empty()).map_or_else(
                        || format!("native uninstall failed: {status}"),
                        |text| text.trim().into(),
                    );
                    let message = if let Some(path) = _request.to_str() {
                        let wrapper = if cfg!(target_os = "macos") {
                            "'./Install AIRK.command'"
                        } else {
                            "./install.sh"
                        };
                        let quoted = path.replace('\'', "'\\''");
                        format!(
                            "{message}\nRun this from the matching AIRK installer folder.\n{wrapper} --resume '{quoted}'"
                        )
                    } else {
                        message
                    };
                    return Err(recovery_error(failed(message), _request));
                }
                confirm_removal_receipt(_operation, _receipt)
                    .map_err(|error| recovery_unknown(failed(format!("{error:#}")), _request))?;
                Ok(process)
            }
        }
    }
}

#[cfg(unix)]
fn confirm_removal_receipt(operation: &SetupOperation, receipt: &Path) -> anyhow::Result<()> {
    use airk_core::install_record::{MAX_SETUP_RECEIPT_BYTES, SetupPhase, SetupReceipt};
    use anyhow::{Context, ensure};

    let name = receipt
        .file_name()
        .and_then(|name| name.to_str())
        .context("invalid receipt name")?;
    let state = receipt.parent().context("removal receipt folder missing")?;
    let bytes = airk_ipc::private_record::read_private(state, name, MAX_SETUP_RECEIPT_BYTES)?
        .with_context(|| format!("native uninstall receipt missing at {}", receipt.display()))?;
    let receipt = SetupReceipt::decode(&bytes)
        .map_err(|error| anyhow::anyhow!("invalid native uninstall receipt: {}", error.code()))?;
    let original = canonical(operation);
    ensure!(
        receipt.operation_id == operation.operation_id
            && receipt.operation_sha256
                == Sha256Digest::from_bytes(Sha256::digest(original).into())
            && receipt.closed
            && receipt.failure.is_none()
            && receipt.reached(SetupPhase::Complete),
        "native uninstall did not record a matching successful result"
    );
    Ok(())
}

/// Start the verified `airk` as the private setup role without a terminal.
fn spawn_setup(airk: &Path, operation: &Path) -> Result<RemovalProcess, ErrorLine> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if airk_ipc::portable_fixture::selected().is_some() {
        return recovery_child::fixture_removal(airk, operation).map(RemovalProcess::Dispatched);
    }
    let child = recovery_child::launch(airk, operation)?;
    #[cfg(windows)]
    return Ok(RemovalProcess::Dispatched(child.id()));
    #[cfg(unix)]
    return Ok(RemovalProcess::Native(child));
}

/// Hand the uninstall of the verified installation to setup and return what
/// was started.
/// Show or resume an admitted CLI removal before trying to discover a live
/// installation. The program pointer may already have been removed.
pub(crate) fn resume_started(purge: bool) -> Result<Option<UninstallResult>, ErrorLine> {
    use airk_core::install_record::{
        MAX_SETUP_OPERATION_BYTES,
        payload_inventory::{INVENTORY_FILE, MAX_INVENTORY_BYTES, PayloadInventory},
        setup_recovery::active::{Stage, Target},
    };
    let pointer = crate::install::pointer_path().map_err(|error| failed(error.to_string()))?;
    let Some(active) = airk_ipc::install_reader::active_owner(&pointer)
        .map_err(|error| failed(format!("{error:#}")))?
    else {
        return Ok(None);
    };
    if let Some(message) =
        airk_ipc::install_reader::retired_portable_refusal(&pointer, Some(&active), None)
    {
        return Err(ErrorLine::new(
            ExitClass::InstallationUnverified,
            "portable_registration_retired",
            false,
            &message,
        ));
    }
    let Target::Remove { installation } = &active.target else {
        return Ok(None);
    };
    if !matches!(
        active.stage,
        Stage::Admitted | Stage::Prepared | Stage::RemovalApplied
    ) || active.operation.requested_by != "airkctl"
    {
        return Ok(None);
    }
    let operation = &active.operation;
    let name = format!("airk-setup-{}", operation.operation_id);
    let durable = pointer
        .parent()
        .ok_or_else(|| failed("installation authority parent missing"))?
        .join("removal-operations")
        .join(&name);
    let temporary = std::env::temp_dir().join(&name);
    let folder = [&durable, &temporary]
        .into_iter()
        .find(|folder| folder.is_dir());
    let Some(folder) = folder else {
        return Err(failed(format!(
            "admitted removal {} has no accessible recovery runtime at {} or {}. Restore the original private recovery folder before retrying. {}",
            operation.operation_id,
            durable.display(),
            temporary.display(),
            active.saved_scope()
        )));
    };
    let held = airk_process::directory::OpenedDirectory::open(folder).map_err(|error| {
        failed(format!(
            "removal recovery folder {}: {error}",
            folder.display()
        ))
    })?;
    airk_ipc::endpoint::require_private_directory_handle(held.as_file())
        .map_err(|error| failed(format!("{error:#}")))?;
    let read = |name: &str, limit| {
        airk_ipc::private_record::read_private_at(&held, name, limit)
            .map_err(|error| failed(format!("{name}: {error:#}")))
    };
    let exact = canonical(operation);
    let original_name = ORIGINAL_REQUEST_FILE;
    let path = folder.join(original_name);
    match read(original_name, MAX_SETUP_OPERATION_BYTES)? {
        Some(saved) if saved == exact => {}
        Some(_) => {
            return Err(recovery_error(
                failed("original removal request changed"),
                &path,
            ));
        }
        None => {
            airk_ipc::private_record::write_private_at(
                &held,
                original_name,
                &exact,
                MAX_SETUP_OPERATION_BYTES,
                false,
            )
            .map_err(|error| failed(format!("restore original removal request: {error:#}")))?;
            held.sync_all().map_err(|error| failed(error.to_string()))?;
        }
    }
    let original_purge = operation.options.delete_indexes == IndexDeletion::Purge;
    if purge != original_purge {
        let command = if original_purge {
            "airk service uninstall --yes --purge-indexes"
        } else {
            "airk service uninstall --yes"
        };
        return Err(recovery_error(
            failed(format!(
                "Continue the originally authorized removal with {command}. If the installed airk is gone, use the airk from the portable AIRK archive for your platform. {}",
                active.saved_scope()
            )),
            &path,
        ));
    }
    let inventory = read(INVENTORY_FILE, MAX_INVENTORY_BYTES)?
        .ok_or_else(|| recovery_error(failed("original removal inventory is missing"), &path))?;
    let inventory = PayloadInventory::decode(&inventory, operation.payload_inventory_sha256)
        .map_err(|error| {
            recovery_error(
                failed(format!("invalid original removal inventory: {error:#}")),
                &path,
            )
        })?;
    let recovery = folder.join("recovery-program");
    let executable = &installation.record.executables.airk;
    let service = recovery.join(&executable.path);
    custody::verify_retained_executable(&recovery, &executable.path)
        .map_err(|error| recovery_error(error, &path))?;
    if inventory.executables.airk != executable.path
        || std::fs::metadata(&service)
            .map_err(|error| failed(error.to_string()))?
            .len()
            != executable.bytes
        || file_digest(&service)? != executable.sha256
    {
        return Err(recovery_error(
            failed("retained removal image changed"),
            &path,
        ));
    }
    crate::install::platform_signature(&installation.record.signing, &[&service])
        .map_err(|(code, message)| recovery_error(failed(format!("{code}: {message}")), &path))?;
    let process = if uses_inno(installation.record.installed_by.installer, cfg!(windows)) {
        let inno = custody::inno(
            Path::new(&installation.pointer.program),
            installation,
            crate::install::platform_signature,
        )
        .map_err(|line| recovery_error(line.into(), &path))?;
        spawn_inno(inno, &path, &service)
    } else {
        spawn_setup(&service, &path)
    }
    .map_err(|line| recovery_unknown(line, &path))?;
    let receipt = Path::new(&operation.locations.state)
        .join("setup")
        .join(format!("{}.json", operation.operation_id));
    let process = process.finish(operation, &path, &receipt)?;
    let value = pending(operation, &path, &recovery, process, &receipt);
    Ok(Some(UninstallResult::new(
        value,
        &service,
        executable.sha256,
        &path,
    )))
}

pub fn launch(
    verified: &Verified,
    delete_indexes: IndexDeletion,
) -> Result<UninstallResult, ErrorLine> {
    launch_with(verified, delete_indexes, crate::install::platform_signature)
}

/// As [`launch`]. `signature` checks the uninstaller and the copied programs.
fn launch_with(
    verified: &Verified,
    delete_indexes: IndexDeletion,
    signature: impl Fn(&Signing, &[&Path]) -> Result<(), (String, String)> + Copy,
) -> Result<UninstallResult, ErrorLine> {
    let pointer = crate::install::pointer_path().map_err(|error| failed(error.to_string()))?;
    if let Some(message) =
        airk_ipc::install_reader::retired_portable_refusal(&pointer, None, Some(&verified.record))
    {
        return Err(unstarted(&message));
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        fixture
            .require_record(&verified.record)
            .map_err(|error| failed(format!("{error:#}")))?;
    }
    let program = PathBuf::from(&verified.pointer.program);
    let program_pin = airk_process::directory::OpenedDirectory::open(&program)
        .map_err(|error| unstarted(&format!("AIRK could not open its program folder: {error}")))?;
    airk_ipc::endpoint::require_private_directory_handle(program_pin.as_file()).map_err(
        |error| {
            unstarted(&format!(
                "AIRK could not open its program folder: {error:#}"
            ))
        },
    )?;
    let image = InstallationImage {
        pointer: verified.pointer.clone(),
        record: verified.record.clone(),
    };
    // Every refusal that a person can fix comes before the copy is made.
    let (inventory_bytes, inventory, inventory_digest) = payload(&pointer, &image, verified)?;
    let runs_inno = uses_inno(verified.record.installed_by.installer, cfg!(windows));
    if runs_inno {
        custody::inno(&program, &image, signature)
            .map_err(|refusal| uninstaller_refused(verified, refusal))?;
    }
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|error| {
        unstarted(&format!(
            "AIRK could not make an ID for the removal: {error}"
        ))
    })?;
    let operation_id = Incarnation::from_bytes(nonce);
    let operation = operation(
        verified,
        operation_id,
        inventory_digest,
        now_unix_ms(),
        delete_indexes,
    );
    let parent = recovery_parent().map_err(|line| {
        unstarted(&format!(
            "AIRK could not make its temporary folder: {}",
            line.message
        ))
    })?;
    if parent.starts_with(
        program.canonicalize().map_err(|error| {
            unstarted(&format!("AIRK could not open its program folder: {error}"))
        })?,
    ) {
        return Err(unstarted(
            "Its temporary folder would be inside the program folder",
        ));
    }
    let mut own =
        OwnFolder::create(&parent, &format!("airk-setup-{operation_id}")).map_err(|error| {
            unstarted(&format!(
                "AIRK could not make its temporary folder: {error:#}"
            ))
        })?;
    let recovery = match retain_program(
        &mut own,
        &program,
        verified,
        &operation,
        (&inventory_bytes, &inventory),
        signature,
    ) {
        Ok(recovery) => recovery,
        // Setup has not been started, so only this process knows the folder.
        Err(line) => {
            let reason = format!(
                "AIRK could not make the copy of its program that a removal needs: {}",
                line.message
            );
            return Err(withdraw(own, &program, unstarted(&reason)));
        }
    };
    drop(program_pin);
    let path = own.path().join(OPERATION_FILE);
    let airk = recovery.join(&inventory.executables.airk);
    admit(own, &program, &airk, &operation, &image)?;
    let process = if runs_inno {
        let inno = custody::inno(&program, &image, signature)
            .map_err(|line| recovery_error(line.into(), &path))?;
        spawn_inno(inno, &path, &airk)
    } else {
        spawn_setup(&airk, &path)
    }
    .map_err(|line| recovery_unknown(line, &path))?;
    let receipt = PathBuf::from(&verified.record.locations.state)
        .join("setup")
        .join(format!("{operation_id}.json"));
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if airk_ipc::portable_fixture::selected().is_some() {
        let process = process.finish(&operation, &path, &receipt)?;
        let value = pending(&operation, &path, &recovery, process, &receipt);
        return Ok(UninstallResult::new(
            value,
            &airk,
            verified.record.executables.airk.sha256,
            &path,
        ));
    }
    // The retained CLI starts hook cleanup before native removal may retire
    // its copy. Inno owns this step for its own uninstall.
    let hooks = if runs_inno {
        None
    } else {
        recovery_child::launch_hook_cleanup(&recovery.join(&inventory.executables.airkctl)).err()
    };
    let process = process.finish(&operation, &path, &receipt)?;
    let mut result = pending(&operation, &path, &recovery, process, &receipt);
    if let Some(line) = hooks {
        result["hooks"] = serde_json::json!({"skipped": line.message});
    }
    Ok(UninstallResult::new(
        result,
        &airk,
        verified.record.executables.airk.sha256,
        &path,
    ))
}

/// The verified inventory of the installed program, with every listed file as
/// installed. A removal needs all of them for its copy.
fn payload(
    pointer: &Path,
    image: &InstallationImage,
    verified: &Verified,
) -> Result<(Vec<u8>, PayloadInventory, Sha256Digest), ErrorLine> {
    let version = &verified.record.version;
    let approved = airk_ipc::install_reader::setup_inventory(pointer, image)
        .map_err(|error| {
            unstarted(&format!(
                "AIRK could not verify the record of its last setup: {error:#}. Run the AIRK {version} installer again and follow its message"
            ))
        })?
        .ok_or_else(|| {
            unstarted(&format!(
                "AIRK has no record that its last setup finished, so it cannot tell which files it may remove. Run the AIRK {version} installer again and follow its message"
            ))
        })?;
    let damage = damage::find(image, approved).map_err(|error| {
        unstarted(&format!(
            "AIRK could not check its program files: {error:#}"
        ))
    })?;
    if !damage.is_empty() {
        return Err(failed(damage.message()));
    }
    let program = Path::new(&verified.pointer.program);
    let (bytes, inventory) = custody::inventory(program, verified).map_err(|line| {
        unstarted(&format!(
            "AIRK could not check its program files: {}",
            line.message
        ))
    })?;
    let digest = Sha256Digest::from_bytes(Sha256::digest(&bytes).into());
    if digest != approved {
        return Err(unstarted(
            "The list of program files changed during the check",
        ));
    }
    Ok((bytes, inventory, digest))
}

fn uninstaller_refused(verified: &Verified, refusal: custody::InnoRefusal) -> ErrorLine {
    let line = match refusal {
        custody::InnoRefusal::Unreadable { path, error, .. } => {
            return failed(format!(
                "{NOTHING_REMOVED} {} {}",
                damage::unread(&path, &error.to_string()),
                damage::TRY_AGAIN
            ));
        }
        custody::InnoRefusal::Unverified(line) => line,
    };
    failed(format!(
        "{NOTHING_REMOVED} AIRK could not verify its uninstaller in {}: {} Repair AIRK first, then run this command again. {}",
        verified.pointer.program,
        sentence(&line.message),
        crate::repair::by_hand(&verified.record.version, &verified.record.target)
    ))
}

/// Write the request and the complete program copy into this run's own folder.
fn retain_program(
    own: &mut OwnFolder,
    program: &Path,
    verified: &Verified,
    operation: &SetupOperation,
    (inventory_bytes, inventory): (&[u8], &PayloadInventory),
    signature: impl Fn(&Signing, &[&Path]) -> Result<(), (String, String)>,
) -> Result<PathBuf, ErrorLine> {
    use airk_core::install_record::setup_recovery::active::{
        EXPECTED_POINTER_FILE, EXPECTED_RECORD_FILE,
    };
    own.publish(OPERATION_FILE, &canonical(operation))
        .map_err(|error| failed(format!("operation file: {error:#}")))?;
    let recovery = custody::retain(
        program,
        own,
        verified,
        inventory_bytes,
        inventory,
        signature,
    )?;
    for (name, bytes) in [
        (EXPECTED_POINTER_FILE, canonical(&verified.pointer)),
        (EXPECTED_RECORD_FILE, canonical(&verified.record)),
    ] {
        own.publish(name, &bytes)
            .map_err(|error| failed(format!("original I4 snapshot: {error:#}")))?;
    }
    own.held()
        .sync_all()
        .map_err(|error| failed(format!("operation sync: {error}")))?;
    Ok(recovery)
}

/// Let the copied Setup admit the removal. Only its own statement that the
/// removal did not start gives this run's folder up. In every other case the
/// folder may belong to an admitted removal, so it stays.
fn admit(
    mut own: OwnFolder,
    program: &Path,
    airk: &Path,
    operation: &SetupOperation,
    image: &InstallationImage,
) -> Result<(), ErrorLine> {
    let path = own.path().join(OPERATION_FILE);
    match admit_removal(airk, &mut own, &path, operation, image) {
        Ok(()) => Ok(()),
        Err(Unadmitted::NotStarted(line)) => Err(withdraw(own, program, line)),
        Err(Unadmitted::Unknown(line)) => Err(recovery_unknown(line, &path)),
    }
}

/// This run's folder is not needed: the removal was never admitted. The
/// refusal stays as it is, and it names no file that is now gone. A folder
/// that is still there is named after it. Only what this run wrote is known to
/// be expendable, so nothing tells the person to delete the rest unseen.
fn withdraw(own: OwnFolder, program: &Path, mut line: ErrorLine) -> ErrorLine {
    let folder = own.path().to_owned();
    line.message = without_copy(&line.message, &folder, program);
    let Err(kept) = own.delete() else {
        return line;
    };
    let folder = plain(&folder);
    line.message.push(' ');
    line.message.push_str(&match kept {
        Kept::Leftover => format!(
            "AIRK could not identify or delete everything in its temporary folder {folder}, so it kept the folder. Check what is in it before you delete it."
        ),
        Kept::Moved => format!(
            "AIRK could not find its temporary folder {folder}, so it could not delete it."
        ),
        Kept::Unproven => format!(
            "AIRK could not confirm that the folder {folder} is its own temporary folder, so it did not delete it. Do not delete it unless you know what is in it."
        ),
    });
    line
}

/// Windows shows a canonical path with a prefix that no person uses.
fn plain(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

/// Name the installed file where the text names its copy in `folder`.
fn without_copy(text: &str, folder: &Path, program: &Path) -> String {
    let copy = folder.join(RECOVERY_PROGRAM);
    let text = text
        .replace(&copy.display().to_string(), &plain(program))
        .replace(&plain(&copy), &plain(program));
    let names_folder = folder
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| text.contains(name));
    if names_folder {
        format!("{NOTHING_REMOVED} AIRK could not prepare the removal.")
    } else {
        text
    }
}

fn uses_inno(installer: airk_core::install_record::Installer, windows: bool) -> bool {
    use airk_core::install_record::Installer;
    match installer {
        Installer::Inno => windows,
        Installer::Portable | Installer::Dmg | Installer::AppFirstLaunch | Installer::InstallSh => {
            false
        }
    }
}

fn pending(
    operation: &SetupOperation,
    path: &Path,
    recovery: &Path,
    process: u32,
    receipt: &Path,
) -> Value {
    json!({
        "started": true,
        "operation_id": operation.operation_id,
        "kind": operation.kind,
        "delete_indexes": operation.options.delete_indexes,
        "process_id": process,
        "receipt": receipt,
        "operation": path,
        "recovery_program": recovery,
    })
}

fn recovery_error(line: ErrorLine, operation: &Path) -> ErrorLine {
    let mut retained = ErrorLine::new(
        line.class,
        &line.code,
        line.retryable,
        &format!(
            "retained original operation {}; {}",
            operation.display(),
            line.message
        ),
    );
    retained.retry_after_ms = line.retry_after_ms;
    retained.native = line.native;
    retained
}

fn recovery_unknown(line: ErrorLine, operation: &Path) -> ErrorLine {
    let mut result = ErrorLine::new(
        ExitClass::OutcomeUnknown,
        "uninstall_outcome_unknown",
        false,
        &format!(
            "retained original operation {}; native admission may have occurred; inspect the original receipt before recovery; {}",
            operation.display(),
            line.message
        ),
    );
    result.native = serde_json::to_value(line).ok();
    result
}

fn recovery_parent() -> Result<PathBuf, ErrorLine> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        return Ok(fixture.recovery());
    }
    let pointer = crate::install::pointer_path().map_err(|error| failed(error.to_string()))?;
    let parent = pointer
        .parent()
        .ok_or_else(|| failed("installation authority parent missing"))?
        .join("removal-operations");
    airk_ipc::endpoint::prepare_root(&parent)
        .map_err(|error| failed(format!("recovery parent: {error:#}")))?;
    parent
        .canonicalize()
        .map_err(|error| failed(format!("recovery parent: {error}")))
}

/// Why the admission program did not admit this removal.
enum Unadmitted {
    /// Setup said so itself, under its lock and after it released the removal.
    NotStarted(ErrorLine),
    /// Anything else. The folder may belong to an admitted removal.
    Unknown(ErrorLine),
}

impl From<ErrorLine> for Unadmitted {
    fn from(line: ErrorLine) -> Self {
        Self::Unknown(line)
    }
}

fn admit_removal(
    airk: &Path,
    own: &mut OwnFolder,
    path: &Path,
    operation: &SetupOperation,
    image: &InstallationImage,
) -> Result<(), Unadmitted> {
    let operation_path = path
        .to_str()
        .ok_or_else(|| failed("operation path is not UTF-8"))?;
    let invocation = airk_process::bounded_command::Invocation::new(
        airk,
        &[
            "__airk_role",
            "setup",
            "--operation",
            operation_path,
            "--admit-removal",
        ],
    );
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let invocation = recovery_child::attach_fixture(invocation);
    // Only a message that appears during this run is this program's own.
    let unanswered = own.lacks(REFUSAL_FILE);
    let output = airk_process::bounded_command::execute(&invocation)
        .map_err(|error| failed(format!("native admission unproven: {error:#}")))?;
    if !output.success {
        if unanswered
            && let Ok(Some(bytes)) =
                airk_ipc::private_record::read_private_at(own.held(), REFUSAL_FILE, 16 * 1024)
            && let Ok(message) = std::str::from_utf8(&bytes)
            && let Some(detail) = message.strip_prefix("removal_not_started: ")
        {
            // Without this the message stays, and so does the folder.
            let _ = own.adopt(REFUSAL_FILE, &bytes);
            return Err(Unadmitted::NotStarted(removal_not_started(&format!(
                "{NOTHING_REMOVED} {}",
                detail.trim()
            ))));
        }
        return Err(failed(format!("native admission refused: {}", output.text)).into());
    }
    let pointer = crate::install::pointer_path().map_err(|error| failed(error.to_string()))?;
    let folder = pointer
        .parent()
        .ok_or_else(|| failed("install pointer parent missing"))?;
    let bytes = airk_ipc::private_record::read_private(
        folder,
        "active-setup.json",
        airk_core::install_record::setup_recovery::MAX_RECOVERY_BYTES,
    )
    .map_err(|error| failed(format!("native admission unproven: {error:#}")))?
    .ok_or_else(|| failed("native admission did not persist its owner"))?;
    use airk_core::install_record::setup_recovery::active::{ActiveSetup, Target};
    let active = ActiveSetup::decode(&bytes, operation)
        .map_err(|error| failed(format!("native admission unproven: {}", error.code())))?;
    match active.target {
        Target::Remove { installation } if installation.as_ref() == image => Ok(()),
        _ => Err(failed("native admission names another original installation").into()),
    }
}

fn spawn_inno(
    inno: custody::Inno,
    operation: &Path,
    recovery_image: &Path,
) -> Result<RemovalProcess, ErrorLine> {
    let arguments: Vec<std::ffi::OsString> = vec![
        "/VERYSILENT".into(),
        "/SUPPRESSMSGBOXES".into(),
        "/NORESTART".into(),
        format!("/AIRKOPERATION={}", operation.display()).into(),
        format!("/AIRKRECOVERYIMAGE={}", recovery_image.display()).into(),
    ];
    #[cfg(windows)]
    {
        let path = inno.path.clone();
        airk_process::detached::spawn_detached_releasing(&path, &arguments, move || drop(inno))
            .map(|child| RemovalProcess::Dispatched(child.id()))
            .map_err(|error| failed(format!("uninstaller launch: {error}")))
    }
    #[cfg(not(windows))]
    {
        let _ = (inno.path, arguments);
        Err(failed("Inno removal requires Windows"))
    }
}

#[cfg(test)]
mod refusal_tests;
#[cfg(test)]
mod tests;

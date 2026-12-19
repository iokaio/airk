// SPDX-License-Identifier: Apache-2.0
//! Decision 172. A private byte copy precedes a single locked NTFS write.
//! A pending transaction is evidence for manual recovery, never a retry request.
use super::{project_windows as native, *};
use airk_core::identity::{Incarnation, Sha256Digest};
use serde::{Deserialize, Serialize};
use std::io;

const SCHEMA: &str = "airk.agent-config-locked-copy/1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyReceipt {
    schema: String,
    marker: RootMarker,
    transaction: Incarnation,
    target_basename: String,
    operation: Operation,
    original: Snapshot,
    backup: NativeIdentity,
    proposed: Snapshot,
    complete: bool,
}

fn guidance(path: &Path) -> String {
    format!(
        "Inspect the live settings and the private copy at {}. Restore manually only after checking both. Do not replay the edit.",
        display_recovery_path(&path.join("before")).display()
    )
}

// Both publication methods share the same marker, lock and capacity limits.
// A different schema cannot be interpreted as a displaced-object receipt.
pub(super) fn admit_copy(
    directory: &OpenedDirectory,
    path: &Path,
    bytes: &[u8],
    marker: &RootMarker,
    transaction: Incarnation,
) -> Result<Option<u64>> {
    let Ok(record) = serde_json::from_slice::<CopyReceipt>(bytes) else {
        return Ok(None);
    };
    let invalid = || {
        refused(format!(
            "Incomplete or invalid locked edit. {}",
            guidance(path)
        ))
    };
    if record.schema != SCHEMA
        || !record.complete
        || record.transaction != transaction
        || &record.marker != marker
        || validate_target_basename(&marker.owner, &record.target_basename).is_err()
        || record.original.identity != record.proposed.identity
        || record.original.length > MAX_INPUT_BYTES
        || record.proposed.length > MAX_INPUT_BYTES
        || record.original.identity == record.backup
        || !marker.root.same_volume(&record.original.identity)
        || !marker.root.same_volume(&record.backup)
        || serde_json::to_vec(&record).map_err(refused)? != bytes
    {
        return Err(invalid());
    }
    for entry in fs::read_dir(path).map_err(refused)? {
        let name = entry.map_err(refused)?.file_name();
        if name != "receipt.json" && name != "before" {
            return Err(invalid());
        }
    }
    let backup_path = path.join("before");
    let mut backup =
        platform::open_file(directory, OsStr::new("before"), &backup_path, false, false)
            .map_err(|_| invalid())?;
    airk_ipc::endpoint::require_private_metadata_handle(&backup).map_err(|_| invalid())?;
    let (copy, _) = capture(&mut backup).map_err(|_| invalid())?;
    if copy.identity != record.backup
        || copy.length != record.original.length
        || copy.sha256 != record.original.sha256
    {
        return Err(invalid());
    }
    Ok(Some(copy.length))
}

fn save_receipt(file: &mut File, record: &CopyReceipt) -> Result<()> {
    let bytes = serde_json::to_vec(record).map_err(recovery_copy_unavailable)?;
    if bytes.len() > MAX_RECEIPT_BYTES {
        return Err(recovery_copy_unavailable(
            "locked edit receipt exceeds bound",
        ));
    }
    write_metadata(file, &bytes)?;
    if capture(file).map_err(recovery_copy_unavailable)?.1 != bytes {
        return Err(recovery_copy_unavailable(
            "cannot verify locked edit receipt",
        ));
    }
    Ok(())
}

fn verify_live(
    edit: &ExistingEdit,
    security: &[u8],
    live: &mut File,
    expected: &[u8],
) -> io::Result<()> {
    native::require_project_parent(&edit.parent, &edit.parent_path)?;
    native::require_binding(&edit.parent, &edit.parent_path, &edit.target_name, live)?;
    native::require_single_stream(live, &edit.target_path)?;
    let (snapshot, bytes) = capture(live)?;
    if snapshot.identity != edit.original.identity
        || bytes != expected
        || native::source_security(live)? != security
    {
        return Err(io::Error::other(
            "configuration identity, permissions or contents changed",
        ));
    }
    Ok(())
}

pub(super) fn publish(
    edit: &ExistingEdit,
    security: &[u8],
    after: &str,
    operation: Operation,
) -> Result<PathBuf> {
    let archive = &edit.archive;
    archive.revalidate(&edit.eligibility)?;
    admit(
        &archive.root,
        &archive.root_path,
        &archive.marker,
        edit.available,
    )?;
    #[cfg(test)]
    super::super::io::observe_before_publish(&edit.target_path);
    let mut live = native::open_source(&edit.parent, &edit.target_name, &edit.target_path, true)
        .map_err(|error| refused(format!("Cannot obtain exclusive access to the reviewed settings. Close other editors and check the file: {error}")))?;
    let before = edit.before.as_bytes();
    verify_live(edit, security, &mut live, before).map_err(refused)?;
    let id = edit.eligibility.transaction;
    let name = id.to_string();
    let directory = native::open_directory(&archive.root, OsStr::new(&name), true)
        .map_err(recovery_copy_unavailable)?;
    airk_ipc::endpoint::require_private_directory_handle(directory.as_file())
        .map_err(recovery_copy_unavailable)?;
    let path = archive.root_path.join(name);
    let backup_path = path.join("before");
    let mut backup = native::create_private_file(&directory, "before", &backup_path)
        .map_err(recovery_copy_unavailable)?;
    let mut receipt =
        native::create_private_file(&directory, "receipt.json", &path.join("receipt.json"))
            .map_err(recovery_copy_unavailable)?;
    let mut record = CopyReceipt {
        schema: SCHEMA.into(),
        marker: archive.marker.clone(),
        transaction: id,
        target_basename: edit
            .target_name
            .to_str()
            .ok_or_else(|| refused("invalid target basename"))?
            .into(),
        operation,
        original: edit.original.clone(),
        backup: platform::identity(&backup).map_err(recovery_copy_unavailable)?,
        proposed: Snapshot {
            identity: edit.original.identity.clone(),
            length: after.len() as u64,
            sha256: Sha256Digest::from_bytes(Sha256::digest(after.as_bytes()).into()),
        },
        complete: false,
    };
    archive.revalidate(&edit.eligibility)?;
    backup
        .write_all(before)
        .map_err(recovery_copy_unavailable)?;
    backup.sync_all().map_err(recovery_copy_unavailable)?;
    save_receipt(&mut receipt, &record)?;
    directory.sync_all().map_err(recovery_copy_unavailable)?;
    archive.root.sync_all().map_err(recovery_copy_unavailable)?;
    let backup_id = record.backup.clone();
    let verify_backup = |backup: &mut File| -> io::Result<()> {
        native::require_binding(&directory, &path, OsStr::new("before"), backup)?;
        airk_ipc::endpoint::require_private_metadata_handle(backup).map_err(io::Error::other)?;
        let (snapshot, bytes) = capture(backup)?;
        if snapshot.identity != backup_id || bytes != before {
            return Err(io::Error::other("cannot verify the private backup"));
        }
        Ok(())
    };
    archive.revalidate(&edit.eligibility)?;
    #[cfg(test)]
    super::tests::observe_locked_backup(&edit.target_path, &backup);
    verify_backup(&mut backup).map_err(|error| {
        recovery_copy_unavailable(format!(
            "{error}. The live file was not written. Inspect the incomplete transaction at {}.",
            display_recovery_path(&path).display()
        ))
    })?;
    verify_live(edit, security, &mut live, before).map_err(refused)?;
    // From here on even a failed write may have modified the user's bytes.
    // Keep both exclusive handles until verification and durable completion.
    let outcome = (|| -> io::Result<()> {
        live.rewind()?;
        #[cfg(test)]
        if super::tests::interrupt_shared_write() {
            live.write_all(&after.as_bytes()[..after.len().min(2)])?;
            return Err(io::Error::other("interrupted settings write"));
        }
        live.write_all(after.as_bytes())?;
        live.set_len(after.len() as u64)?;
        live.sync_all()?;
        verify_live(edit, security, &mut live, after.as_bytes())?;
        verify_backup(&mut backup)?;
        native::require_binding(&directory, &path, OsStr::new("receipt.json"), &receipt)?;
        #[cfg(test)]
        if FAIL_FINAL_RECORD.with(std::cell::Cell::get) {
            return Err(io::Error::other("interrupted completion"));
        }
        record.complete = true;
        save_receipt(&mut receipt, &record).map_err(|error| io::Error::other(error.to_string()))?;
        Ok(())
    })();
    outcome.map_err(|error| EditFailure {
        kind: EditFailureKind::OutcomeUnknown,
        message: format!(
            "The settings write may be incomplete ({error}). {}",
            guidance(&path)
        ),
    })?;
    Ok(backup_path)
}

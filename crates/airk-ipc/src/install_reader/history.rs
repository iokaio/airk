// SPDX-License-Identifier: Apache-2.0
//! Exact existing private history/receipt proof; no current-image authority.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::{
        Installer, Locations, MAX_SETUP_RECEIPT_BYTES, SetupReceipt, canonical,
        setup_recovery::{
            InstallationImage, MAX_RECOVERY_BYTES, RootIdentity,
            active::{ActiveSetup, Stage, Target},
        },
    },
};
use airk_process::directory::{ObjectIdentity, OpenedDirectory};
use anyhow::{Context, Result, ensure};
use std::{ffi::OsStr, path::Path};

const HISTORY: &str = "setup-history";

fn authority_identity(authority: &OpenedDirectory) -> Result<RootIdentity> {
    Ok(match authority.identity()? {
        ObjectIdentity::Unix { device, inode } => RootIdentity::Unix { device, inode },
        ObjectIdentity::Windows {
            volume_serial,
            file_id,
        } => RootIdentity::Windows {
            volume_serial,
            file_id: file_id.iter().map(|byte| format!("{byte:02x}")).collect(),
        },
    })
}

/// Location hint from settled Keep metadata. Native setup verifies custody and
/// completion before adopting these roots.
pub fn keep_locations(active: &ActiveSetup) -> Option<Locations> {
    let kept = active.kept_installation()?;
    let record = kept.installation.record;
    matches!(
        record.installed_by.installer,
        Installer::Inno | Installer::Portable
    )
    .then_some(record.locations)
}

/// A selected record and the private history directory from which it was read.
pub struct ArchivedKeep {
    pub active: ActiveSetup,
    history: OpenedDirectory,
}

impl ArchivedKeep {
    /// Recheck the exact canonical bytes and archive identity before admission.
    pub fn verify(&self, authority: &OpenedDirectory) -> Result<()> {
        let named = authority.open_child(OsStr::new(HISTORY))?;
        ensure!(
            self.active.authority_root == authority_identity(authority)?
                && named.identity()? == self.history.identity()?,
            "kept_data_unverified: setup history authority changed"
        );
        let name = format!("{}.json", self.active.operation.operation_id);
        ensure!(
            crate::private_record::read_private_at(&self.history, &name, MAX_RECOVERY_BYTES)?
                .as_deref()
                == Some(canonical(&self.active).as_slice()),
            "kept_data_unverified: archived uninstall changed"
        );
        Ok(())
    }
}

/// Select the most recently admitted archived Keep removal for these exact four
/// roots. An equal newest admission time cannot establish their order.
pub fn archived_keep(pointer: &Path, locations: &Locations) -> Result<Option<ArchivedKeep>> {
    let folder = pointer
        .parent()
        .context("install authority parent missing")?;
    let authority = match OpenedDirectory::open(folder) {
        Ok(root) => root,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    crate::endpoint::require_private_directory_handle(authority.as_file())?;
    let history = match authority.open_child(OsStr::new(HISTORY)) {
        Ok(history) => history,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    crate::endpoint::require_private_directory_handle(history.as_file())?;
    let authority_id = authority_identity(&authority)?;
    let mut newest: Option<ActiveSetup> = None;
    let mut tied = false;
    for entry in std::fs::read_dir(folder.join(HISTORY))? {
        let name = entry?.file_name();
        let Some((name, id)) = name.to_str().and_then(|name| {
            let id = name.strip_suffix(".json")?.parse::<Incarnation>().ok()?;
            Some((name, id))
        }) else {
            continue;
        };
        let bytes = crate::private_record::read_private_at(&history, name, MAX_RECOVERY_BYTES)?
            .context("private history entry vanished")?;
        let preview: ActiveSetup = serde_json::from_slice(&bytes)
            .with_context(|| format!("malformed private history record {name}"))?;
        if preview.operation.locations.retained_paths() != locations.retained_paths()
            || keep_locations(&preview).is_none()
        {
            continue;
        }
        let active = ActiveSetup::decode(&bytes, &preview.operation)
            .map_err(|error| anyhow::anyhow!("private history record {name}: {}", error.code()))?;
        ensure!(
            active.operation.operation_id == id && active.authority_root == authority_id,
            "kept_data_unverified: archived uninstall filename or authority differs"
        );
        match newest
            .as_ref()
            .map(|old| active.admitted_unix_ms.cmp(&old.admitted_unix_ms))
        {
            None | Some(std::cmp::Ordering::Greater) => {
                newest = Some(active);
                tied = false;
            }
            Some(std::cmp::Ordering::Equal) => tied = true,
            Some(std::cmp::Ordering::Less) => {}
        }
    }
    ensure!(
        history.identity()? == OpenedDirectory::open(&folder.join(HISTORY))?.identity()?,
        "kept_data_unverified: setup history directory changed"
    );
    ensure!(
        !tied,
        "kept_data_ambiguous: multiple archived uninstalls match the locations at the newest admission time"
    );
    let selected = newest.map(|active| ArchivedKeep { active, history });
    if let Some(archive) = &selected {
        archive.verify(&authority)?;
    }
    Ok(selected)
}

pub fn completed_inventory(
    pointer: &Path,
    image: &InstallationImage,
) -> Result<Option<Sha256Digest>> {
    image
        .validate()
        .map_err(|error| anyhow::anyhow!("invalid I4 image: {}", error.code()))?;
    let authority = OpenedDirectory::open(
        pointer
            .parent()
            .context("install authority parent missing")?,
    )?;
    crate::endpoint::require_private_directory_handle(authority.as_file())?;
    let name = format!("{}.json", image.record.installed_by.operation_id);
    let mut candidates = Vec::new();
    if let Some(raw) =
        crate::private_record::read_private_at(&authority, "active-setup.json", MAX_RECOVERY_BYTES)?
    {
        let preview: ActiveSetup = serde_json::from_slice(&raw)?;
        let active = ActiveSetup::decode(&raw, &preview.operation)
            .map_err(|error| anyhow::anyhow!("private setup owner invalid: {}", error.code()))?;
        if active.operation.operation_id == image.record.installed_by.operation_id {
            ensure!(
                active.stage == Stage::Settled,
                "installation_in_progress: original setup has not settled"
            );
            candidates.push(active);
        }
    }
    match authority.open_child(OsStr::new(HISTORY)) {
        Ok(history) => {
            if let Some(raw) =
                crate::private_record::read_private_at(&history, &name, MAX_RECOVERY_BYTES)?
            {
                let preview: ActiveSetup = serde_json::from_slice(&raw)?;
                let active = ActiveSetup::decode(&raw, &preview.operation).map_err(|error| {
                    anyhow::anyhow!("private history invalid: {}", error.code())
                })?;
                ensure!(
                    active.operation.operation_id == image.record.installed_by.operation_id,
                    "private history filename/operation mismatch"
                );
                candidates.push(active);
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let identity = authority_identity(&authority)?;
    let mut approved = None;
    for active in candidates {
        ensure!(
            active.stage == Stage::Settled && active.authority_root == identity,
            "completed private history authority changed"
        );
        let Target::Place { publication } = &active.target else {
            anyhow::bail!("completed inventory history is not placing")
        };
        ensure!(
            publication.candidate == *image,
            "completed private history names another I4 image"
        );
        let setup =
            OpenedDirectory::open(&Path::new(&active.operation.locations.state).join("setup"))?;
        let raw = crate::private_record::read_private_at(
            &setup,
            &format!("{}.json", active.operation.operation_id),
            MAX_SETUP_RECEIPT_BYTES,
        )?
        .context("completed private history receipt missing")?;
        let receipt = SetupReceipt::decode(&raw)
            .map_err(|error| anyhow::anyhow!("original receipt invalid: {}", error.code()))?;
        active
            .validate_settlement(&receipt)
            .map_err(|error| anyhow::anyhow!("original setup incomplete: {}", error.code()))?;
        let digest = active.operation.payload_inventory_sha256;
        ensure!(
            approved.is_none_or(|prior| prior == digest),
            "conflicting original inventory proofs"
        );
        approved = Some(digest);
    }
    Ok(approved)
}

#[cfg(test)]
mod tests;

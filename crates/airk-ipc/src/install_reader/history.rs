// SPDX-License-Identifier: Apache-2.0
//! Exact existing private history/receipt proof; no current-image authority.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::{
        Installer, Locations, MAX_SETUP_RECEIPT_BYTES, Refusal, SetupReceipt, canonical,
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
    (record.installed_by.installer == Installer::Inno).then_some(record.locations)
}

/// Match all four retained roles, folding Windows paths like the setup location checks.
pub fn same_retained_locations(left: &Locations, right: &Locations) -> bool {
    left.retained_paths()
        .into_iter()
        .zip(right.retained_paths())
        .all(|(left, right)| {
            left == right || (cfg!(windows) && left.to_lowercase() == right.to_lowercase())
        })
}

/// Every settled setup of this installation authority: `active`, when it is
/// settled, and the private history. They are location hints. `matching_keep`
/// and native setup prove a record before its folders are used.
pub fn settled_setups(pointer: &Path, active: Option<&ActiveSetup>) -> Result<Vec<ActiveSetup>> {
    let mut found: Vec<ActiveSetup> = active
        .filter(|record| record.stage == Stage::Settled)
        .cloned()
        .into_iter()
        .collect();
    let folder = pointer
        .parent()
        .context("install authority parent missing")?;
    let history = match OpenedDirectory::open(&folder.join(HISTORY)) {
        Ok(history) => history,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(error.into()),
    };
    crate::endpoint::require_private_directory_handle(history.as_file())?;
    for entry in std::fs::read_dir(folder.join(HISTORY))? {
        let name = entry?.file_name();
        let Some((name, id)) = name.to_str().and_then(|name| {
            let id = name.strip_suffix(".json")?.parse::<Incarnation>().ok()?;
            Some((name, id))
        }) else {
            continue;
        };
        if found
            .first()
            .is_some_and(|record| record.operation.operation_id == id)
        {
            continue;
        }
        let bytes = crate::private_record::read_private_at(&history, name, MAX_RECOVERY_BYTES)?
            .context("private history entry vanished")?;
        let record: ActiveSetup = serde_json::from_slice(&bytes)
            .with_context(|| format!("malformed private history record {name}"))?;
        if record.stage == Stage::Settled && record.operation.operation_id == id {
            found.push(record);
        }
    }
    Ok(found)
}

/// A selected Keep record and its custody at the active slot or in history.
pub struct KeepRecord {
    pub active: ActiveSetup,
    history: Option<OpenedDirectory>,
}

impl KeepRecord {
    pub fn is_active(&self) -> bool {
        self.history.is_none()
    }

    /// Recheck the exact canonical bytes and custody before admission.
    pub fn verify(&self, authority: &OpenedDirectory) -> Result<()> {
        ensure!(
            self.active
                .authority_root
                .matches_live(&authority_identity(authority)?),
            "kept_data_unverified: setup authority changed"
        );
        let (directory, name) = if let Some(history) = &self.history {
            let named = authority.open_child(OsStr::new(HISTORY))?;
            ensure!(
                named.identity()? == history.identity()?,
                "kept_data_unverified: setup history authority changed"
            );
            (
                history,
                format!("{}.json", self.active.operation.operation_id),
            )
        } else {
            (authority, "active-setup.json".into())
        };
        ensure!(
            crate::private_record::read_private_at(directory, &name, MAX_RECOVERY_BYTES)?
                .as_deref()
                == Some(canonical(&self.active).as_slice()),
            "kept_data_unverified: settled uninstall changed"
        );
        Ok(())
    }
}

/// Only the newest matching settlement can establish Keep custody. A later
/// placement or Delete removal supersedes older Keep records for the same roots.
pub fn matching_keep(
    pointer: &Path,
    locations: &Locations,
    active: Option<&ActiveSetup>,
) -> Result<Option<KeepRecord>> {
    if active.is_some_and(|record| {
        record.stage != Stage::Settled || !matches!(record.target, Target::Remove { .. })
    }) {
        return Ok(None);
    }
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
        Ok(history) => Some(history),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let authority_id = authority_identity(&authority)?;
    let current =
        active.filter(|record| same_retained_locations(&record.operation.locations, locations));
    let mut newest = current.cloned().map(|record| (record, false));
    let mut tied = false;
    if let Some(history) = &history {
        crate::endpoint::require_private_directory_handle(history.as_file())?;
        for entry in std::fs::read_dir(folder.join(HISTORY))? {
            let name = entry?.file_name();
            let Some((name, id)) = name.to_str().and_then(|name| {
                let id = name.strip_suffix(".json")?.parse::<Incarnation>().ok()?;
                Some((name, id))
            }) else {
                continue;
            };
            let bytes = crate::private_record::read_private_at(history, name, MAX_RECOVERY_BYTES)?
                .context("private history entry vanished")?;
            let preview: ActiveSetup = serde_json::from_slice(&bytes)
                .with_context(|| format!("malformed private history record {name}"))?;
            if !same_retained_locations(&preview.operation.locations, locations) {
                continue;
            }
            let active = ActiveSetup::decode(&bytes, &preview.operation).map_err(|error| {
                anyhow::anyhow!("private history record {name}: {}", error.code())
            })?;
            ensure!(
                active.stage == Stage::Settled
                    && active.operation.operation_id == id
                    && active.authority_root.matches_live(&authority_id),
                "kept_data_unverified: archived settlement, filename or authority differs"
            );
            if let Some(current) = current.filter(|current| current.operation.operation_id == id) {
                ensure!(
                    *current == active,
                    "kept_data_unverified: active and archived settlement differ"
                );
                continue;
            }
            match &newest {
                Some((old, _)) if active.admitted_unix_ms < old.admitted_unix_ms => {}
                Some((old, _)) if active.admitted_unix_ms == old.admitted_unix_ms => {
                    tied |= keep_locations(&active).is_some() || keep_locations(old).is_some();
                }
                _ => {
                    newest = Some((active, true));
                    tied = false;
                }
            }
        }
        ensure!(
            history.identity()? == OpenedDirectory::open(&folder.join(HISTORY))?.identity()?,
            "kept_data_unverified: setup history directory changed"
        );
    }
    ensure!(
        !tied,
        "kept_data_ambiguous: multiple settlements match the locations at the newest admission time"
    );
    if let Some((record, true)) = &newest
        && record.kept_installation().is_some_and(|kept| {
            kept.installation.record.installed_by.installer == Installer::Portable
        })
    {
        anyhow::bail!(
            "kept_data_format_unsupported: an archived portable Keep owns these locations. Choose separate locations to start fresh"
        );
    }
    let Some((active, archived)) = newest.filter(|(record, _)| keep_locations(record).is_some())
    else {
        return Ok(None);
    };
    let result = KeepRecord {
        active,
        history: history.filter(|_| archived),
    };
    result.verify(&authority)?;
    Ok(Some(result))
}

/// Locate the canonical active operation under this installation authority.
pub fn active_owner(pointer: &Path) -> Result<Option<ActiveSetup>> {
    read_active_owner(pointer, false)
}

/// Observe current custody or a settled schema-1 Inno predecessor so Setup
/// can classify retired registrations before dispatching its own admission.
pub fn active_owner_for_setup_review(pointer: &Path) -> Result<Option<ActiveSetup>> {
    read_active_owner(pointer, true)
}

fn read_active_owner(pointer: &Path, allow_inno_predecessor: bool) -> Result<Option<ActiveSetup>> {
    let folder = pointer
        .parent()
        .context("install authority parent missing")?;
    let authority = match OpenedDirectory::open(folder) {
        Ok(authority) => authority,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    crate::endpoint::require_private_directory_handle(authority.as_file())?;
    let Some(raw) = crate::private_record::read_private_at(
        &authority,
        "active-setup.json",
        MAX_RECOVERY_BYTES,
    )?
    else {
        return Ok(None);
    };
    let preview: ActiveSetup = serde_json::from_slice(&raw)?;
    let active = match ActiveSetup::decode(&raw, &preview.operation) {
        Err(Refusal::UnknownSchema) if allow_inno_predecessor && raw == canonical(&preview) => {
            preview.validate_inno_predecessor().map(|()| preview)
        }
        outcome => outcome,
    }
    .map_err(|error| anyhow::anyhow!("invalid active setup: {}", error.code()))?;
    ensure!(
        active
            .authority_root
            .matches_live(&authority_identity(&authority)?),
        "setup authority changed"
    );
    Ok(Some(active))
}

/// Why an unfinished setup of this user refuses an ordinary start. The detached
/// service has no terminal, so its client reads the reason here. `control` limits the
/// answer to the installation that the client starts. This explains and admits nothing.
pub fn start_refusal(pointer: &Path, control: Option<&Path>) -> Option<String> {
    let authority = OpenedDirectory::open(pointer.parent()?).ok()?;
    let raw =
        crate::private_record::read_private_at(&authority, "active-setup.json", MAX_RECOVERY_BYTES)
            .ok()??;
    let preview: ActiveSetup = serde_json::from_slice(&raw).ok()?;
    let active = ActiveSetup::decode(&raw, &preview.operation).ok()?;
    if let Some(control) = control {
        let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let control = canonical(control);
        let owns = |state: &str| canonical(Path::new(state)) == control;
        let prior = match &active.target {
            Target::Place { publication } => publication.prior.as_ref(),
            _ => None,
        };
        if !owns(&active.operation.locations.state)
            && !prior.is_some_and(|image| owns(&image.record.locations.state))
        {
            return None;
        }
    }
    if active.stage == Stage::PairPublished
        && authority_identity(&authority)
            .is_ok_and(|identity| active.authority_root.matches_live(&identity))
        && let Target::Place { publication } = &active.target
        && super::read_metadata(pointer).ok().flatten().as_ref() == Some(&publication.candidate)
        && setup_receipt(&active).is_ok_and(|receipt| active.validate_completion(&receipt).is_ok())
    {
        return None;
    }
    active.start_refusal()
}

fn setup_receipt(active: &ActiveSetup) -> Result<SetupReceipt> {
    let setup = OpenedDirectory::open(&Path::new(&active.operation.locations.state).join("setup"))?;
    let raw = crate::private_record::read_private_at(
        &setup,
        &format!("{}.json", active.operation.operation_id),
        MAX_SETUP_RECEIPT_BYTES,
    )?
    .context("completed private history receipt missing")?;
    SetupReceipt::decode(&raw)
        .map_err(|error| anyhow::anyhow!("original receipt invalid: {}", error.code()))
}

pub fn completed_inventory(
    pointer: &Path,
    image: &InstallationImage,
) -> Result<Option<Sha256Digest>> {
    inventory_proof(pointer, image, false)
        .map(|owner| owner.map(|owner| owner.operation.payload_inventory_sha256))
}

/// A verified replacement or removal can use the exact inventory of a
/// published candidate whose startup or finalization failed.
pub fn setup_inventory(pointer: &Path, image: &InstallationImage) -> Result<Option<Sha256Digest>> {
    setup_placement(pointer, image)
        .map(|owner| owner.map(|owner| owner.operation.payload_inventory_sha256))
}

/// Native setup can recover the exact original root bindings from the same
/// published-operation and receipt proof used for inventory admission.
pub fn setup_placement(pointer: &Path, image: &InstallationImage) -> Result<Option<ActiveSetup>> {
    inventory_proof(pointer, image, true)
}

fn inventory_proof(
    pointer: &Path,
    image: &InstallationImage,
    allow_failed: bool,
) -> Result<Option<ActiveSetup>> {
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
            if allow_failed
                && candidates.is_empty()
                && let Some(active) = superseded_publication(
                    &history,
                    pointer
                        .parent()
                        .context("install authority parent missing")?,
                    image.record.installed_by.operation_id,
                )?
            {
                candidates.push(active);
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let identity = authority_identity(&authority)?;
    let mut approved: Option<ActiveSetup> = None;
    for active in candidates {
        ensure!(
            active.authority_root.matches_live(&identity),
            "completed private history authority changed"
        );
        let Target::Place { publication } = &active.target else {
            anyhow::bail!("completed inventory history is not placing")
        };
        ensure!(
            publication.candidate == *image,
            "completed private history names another I4 image"
        );
        let completion = setup_receipt(&active).and_then(|receipt| {
            if allow_failed
                && (active.validate_failed_publication(&receipt).is_ok()
                    || active.validate_interrupted_publication(&receipt).is_ok())
            {
                return Ok(());
            }
            active
                .validate_completion(&receipt)
                .map_err(|error| anyhow::anyhow!("original setup incomplete: {}", error.code()))
        });
        if active.stage == Stage::Settled {
            completion?;
        } else {
            completion.with_context(|| {
                format!(
                    "installation_in_progress: operation {} still owns setup. {}",
                    active.operation.operation_id,
                    active.unfinished_guidance(),
                )
            })?;
        }
        ensure!(
            approved.as_ref().is_none_or(|prior| {
                prior.operation.payload_inventory_sha256
                    == active.operation.payload_inventory_sha256
                    && prior.selected_roots == active.selected_roots
            }),
            "conflicting original setup proofs"
        );
        approved = Some(active);
    }
    Ok(approved)
}

fn superseded_publication(
    history: &OpenedDirectory,
    authority_path: &Path,
    operation_id: Incarnation,
) -> Result<Option<ActiveSetup>> {
    use sha2::{Digest, Sha256};
    let folder = match history.open_child(OsStr::new("superseded")) {
        Ok(folder) => folder,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    crate::endpoint::require_private_directory_handle(folder.as_file())?;
    let prefix = format!("{operation_id}-");
    let mut found = None;
    for (index, entry) in
        std::fs::read_dir(authority_path.join(HISTORY).join("superseded"))?.enumerate()
    {
        ensure!(index < 8192, "too many superseded setup records");
        let name = entry?.file_name();
        let Some(name) = name.to_str().filter(|name| name.starts_with(&prefix)) else {
            continue;
        };
        let raw = crate::private_record::read_private_at(&folder, name, MAX_RECOVERY_BYTES)?
            .context("superseded setup record disappeared")?;
        let preview: ActiveSetup = serde_json::from_slice(&raw)?;
        let active = ActiveSetup::decode(&raw, &preview.operation)
            .map_err(|error| anyhow::anyhow!("invalid superseded setup: {}", error.code()))?;
        let digest = Sha256Digest::from_bytes(Sha256::digest(&raw).into());
        ensure!(
            active.operation.operation_id == operation_id
                && name == format!("{prefix}{digest}.json"),
            "superseded setup record changed"
        );
        if active.stage == Stage::PairPublished {
            ensure!(found.is_none(), "conflicting superseded setup records");
            found = Some(active);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests;

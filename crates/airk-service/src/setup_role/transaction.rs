// SPDX-License-Identifier: Apache-2.0
//! Native custody for the reviewed private setup owner. Ordinary I4 readers
//! remain strict; only this exact-operation path classifies interrupted bytes.
use super::{Installed, files, in_place, plan};
use airk_core::{
    identity::Incarnation,
    install_record::{
        InstallRecord, Locations, MAX_POINTER_BYTES, MAX_RECORD_BYTES, RECORD_FILE, SetupOperation,
        SetupReceipt, canonical,
        setup_recovery::{
            InstallationImage, MAX_RECOVERY_BYTES, PublicationPosition, PublicationReceipt,
            RetainedRoots, RootIdentity, RootObservation,
            active::{
                ACTIVE_SCHEMA, ActiveSetup, CreatedRoot, RootBinding, RootBindings, RootSnapshot,
                Stage, Target,
            },
        },
    },
};
use airk_process::directory::{DirectoryHandles, ObjectIdentity, OpenedDirectory};
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

pub(super) const ACTIVE_FILE: &str = "active-setup.json";

fn validate_active(active: &ActiveSetup) -> Result<()> {
    active.validate().map_err(refusal)?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        fixture.require_active(active)?;
    }
    Ok(())
}

/// Original admission survives a crash before the first main receipt write.
/// This grants no effects; full live-root/custody checks follow under the lock.
pub(super) fn admission_time(
    pointer: &Path,
    operation: &SetupOperation,
    digest: airk_core::identity::Sha256Digest,
) -> Result<Option<u64>> {
    let folder = pointer.parent().context("pointer parent")?;
    let Some(bytes) = optional(&folder.join(ACTIVE_FILE), MAX_RECOVERY_BYTES)? else {
        return Ok(None);
    };
    let active: ActiveSetup = serde_json::from_slice(&bytes)?;
    validate_active(&active)?;
    ensure!(
        canonical(&active) == bytes,
        "setup_owner_refused: noncanonical active owner"
    );
    if active.operation != *operation || active.operation_sha256 != digest {
        return Ok(None);
    }
    let directory = OpenedDirectory::open(folder)?;
    airk_ipc::endpoint::require_private_directory_handle(directory.as_file())?;
    ensure!(
        active.authority_root.matches_live(&native(&directory)?),
        "setup_owner_refused: authority changed"
    );
    Ok(Some(active.admitted_unix_ms))
}

/// An unsettled setup owner of another operation that can no longer finish:
/// its own receipt is closed with a failure, or its operation lifetime has
/// expired (a crash or power loss). Recorded decision 15 Nov 2026
/// (setup_role CONTRACT "Abandoned setup takeover").
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Abandoned {
    pub operation_id: Incarnation,
    pub stage: Stage,
    pub failed: bool,
    pub removal: bool,
    /// It was replacing an installation, which is still the current one unless
    /// the new pair is already published.
    pub replacement: bool,
}

impl Abandoned {
    /// An installation exists that the next setup must prove first, so this
    /// owner stays until that setup is admitted in its place.
    pub fn keeps_installation(&self) -> bool {
        !self.removal && (self.replacement || self.published())
    }

    pub fn published(&self) -> bool {
        self.stage == Stage::PairPublished
    }

    pub fn describe(&self) -> String {
        format!(
            "earlier {} {} {} at stage {:?}",
            if self.removal { "removal" } else { "setup" },
            self.operation_id,
            if self.failed {
                "failed"
            } else {
                "was interrupted"
            },
            self.stage
        )
    }
}

/// Read-only classification (no lock): the active owner's exact bytes when it
/// belongs to another operation and is abandoned. A settled owner, this same
/// operation and a live (unexpired, unfailed) owner all return `None`; the
/// ordinary owner admission then applies unchanged.
pub(super) fn abandoned_owner(
    pointer: &Path,
    operation: &SetupOperation,
    now_unix_ms: u64,
) -> Result<Option<(Abandoned, Vec<u8>)>> {
    let folder = pointer.parent().context("pointer parent")?;
    let Some(bytes) = optional(&folder.join(ACTIVE_FILE), MAX_RECOVERY_BYTES)? else {
        return Ok(None);
    };
    let active: ActiveSetup = serde_json::from_slice(&bytes)?;
    validate_active(&active)?;
    ensure!(
        canonical(&active) == bytes,
        "setup_owner_refused: noncanonical active owner"
    );
    let removal = plan::removes(active.operation.kind);
    if active.operation == *operation
        || active.stage == Stage::Settled
        || removal && active.stage != Stage::Admitted
    {
        return Ok(None);
    }
    // A Unix replacement enters custody before it drains the old installation.
    // Its original request remains recoverable even if staging was interrupted.
    if let Target::Place { publication } = &active.target
        && active.stage != Stage::PairPublished
        && publication
            .prior
            .as_ref()
            .is_some_and(|prior| in_place::is_unix_replacement(&active.operation, &prior.record))
    {
        return Ok(None);
    }
    // The receipt may be unreadable or gone with its state folder; then only
    // expiry can prove abandonment.
    let receipt = files::read_receipt(
        Path::new(&active.operation.locations.state),
        &active.operation.operation_id,
    );
    let observed = receipt.as_ref().ok().and_then(Option::as_ref);
    if active.stage == Stage::PairPublished {
        if !observed.is_some_and(|receipt| {
            active.validate_failed_publication(receipt).is_ok()
                || active.validate_interrupted_publication(receipt).is_ok()
        }) || observed.is_some_and(|receipt| active.validate_completion(receipt).is_ok())
        {
            return Ok(None);
        }
        let owner = Owner::observe_record(pointer, active.clone())?;
        let installed = owner
            .existing(pointer)?
            .context("published setup candidate is missing")?;
        ensure!(
            image(&installed) == *owner.candidate()?,
            "published setup candidate changed"
        );
    }
    let failed = observed.is_some_and(|receipt| {
        receipt.closed
            && receipt.failure.is_some()
            && receipt.operation_id == active.operation.operation_id
            && receipt.operation_sha256 == active.operation_sha256
    });
    if !failed && now_unix_ms < active.operation.expires_unix_ms {
        return Ok(None);
    }
    if removal {
        let unchanged = || -> Result<()> {
            ensure!(
                removal_receipt_before_effects(&active.operation, receipt?.as_ref(), false),
                "the previous receipt cannot prove that removal stopped before drain"
            );
            Owner::observe_record(pointer, active.clone())?.require_unstarted_removal(pointer)
        };
        unchanged().with_context(|| {
            let guidance = Owner::observe_record(pointer, active.clone()).map_or_else(
                |_| active.unfinished_guidance(),
                |owner| owner.unfinished_guidance(),
            );
            format!(
                "removal_ownership_unproven: AIRK cannot verify that the earlier removal left the installation unchanged. {guidance}"
            )
        })?;
    }
    Ok(Some((
        Abandoned {
            operation_id: active.operation.operation_id,
            stage: active.stage,
            failed,
            removal,
            replacement: matches!(
                &active.target,
                Target::Place { publication } if publication.prior.is_some()
            ),
        },
        bytes,
    )))
}

/// Older builds did not advance the stage until after drain. Only an exact
/// receipt with no work recorded before drain proves they never began it.
/// The current caller can allow Locked when it acquired that phase itself
/// after observing a pristine owner, and still holds the installation lock.
pub(super) fn removal_receipt_before_effects(
    operation: &SetupOperation,
    receipt: Option<&SetupReceipt>,
    allow_locked: bool,
) -> bool {
    receipt.is_none_or(|receipt| {
        receipt.operation_id == operation.operation_id
            && receipt.operation_sha256 == files::digest_bytes(&canonical(operation))
            && receipt.kind == operation.kind
            && receipt.expires_unix_ms == operation.expires_unix_ms
            && (!receipt.closed || receipt.failure.is_some())
            && receipt.retired.is_empty()
            && (allow_locked || receipt.leftovers.is_empty())
            && receipt.steps.iter().all(|step| {
                allow_locked && step.phase == airk_core::install_record::SetupPhase::Locked
            })
    })
}

/// Under the installation lock, release only this exact unstarted removal.
/// If an effect could have been attempted, retain the original authority.
pub(super) fn release_refused_removal(
    pointer: &Path,
    operation: &SetupOperation,
    allow_locked: bool,
) -> Result<bool> {
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?;
    if !removal_receipt_before_effects(operation, receipt.as_ref(), allow_locked) {
        return Ok(false);
    }
    let Some((active, bytes)) = read_active(pointer)? else {
        return Ok(true);
    };
    if active.operation != *operation {
        return Ok(true);
    }
    if active.stage != Stage::Admitted {
        return Ok(false);
    }
    let owner = Owner::observe_record(pointer, active)?;
    owner.require_unstarted_removal(pointer)?;
    let Target::Remove { installation } = &owner.active.target else {
        bail!("refused owner is not a removal");
    };
    let prior = airk_ipc::install_reader::setup_placement(pointer, installation)?
        .filter(|prior| prior.stage == Stage::Settled);
    if let Some(prior) = prior {
        // Restore the exact installed settlement so startup keeps its original
        // data/state identity guard and its cache/log recovery.
        let original = Owner::observe_record(pointer, prior)?;
        airk_ipc::private_record::write_private_at(
            &owner.authority,
            ACTIVE_FILE,
            &canonical(&original.active),
            MAX_RECOVERY_BYTES,
            true,
        )?;
    } else {
        airk_ipc::private_record::remove_private_at(&owner.authority, ACTIVE_FILE, &bytes)?;
    }
    owner.authority.sync_all()?;
    Ok(true)
}

/// Report the original unsettled removal even after its current pointer is gone.
pub(super) fn pending_removal(pointer: &Path) -> Result<Option<Incarnation>> {
    Ok(Owner::observe_where(pointer, |active| {
        plan::removes(active.operation.kind) && active.stage != Stage::Settled
    })?
    .map(|owner| owner.active.operation.operation_id))
}

/// Under the installation lock, archive an abandoned owner of another
/// operation to `setup-history/superseded/` and remove it, so this verified
/// operation can be admitted. Its published I4 pair (if any) stays current and
/// becomes this operation's existing installation; nothing else is changed.
pub(super) fn supersede_abandoned(
    pointer: &Path,
    operation: &SetupOperation,
    now_unix_ms: u64,
) -> Result<Option<Abandoned>> {
    let Some((abandoned, bytes)) = archive_abandoned(pointer, operation, now_unix_ms)? else {
        return Ok(None);
    };
    let authority = OpenedDirectory::open(pointer.parent().context("pointer parent")?)?;
    airk_ipc::private_record::remove_private_at(&authority, ACTIVE_FILE, &bytes)?;
    authority.sync_all()?;
    Ok(Some(abandoned))
}

/// The folder at `path` is the one the unfinished, never published placement
/// created for `role`, or took over from such a placement itself: admission
/// refuses every other folder that already exists.
pub(super) fn unpublished_root(pointer: &Path, role: &str, path: &Path) -> Result<bool> {
    let Some((active, _)) = read_active(pointer)? else {
        return Ok(false);
    };
    let Target::Place { publication } = &active.target else {
        return Ok(false);
    };
    let moved = publication
        .prior
        .as_ref()
        .is_some_and(|prior| in_place::replaces_storage(&prior.record));
    if !moved || !matches!(active.stage, Stage::Admitted | Stage::Prepared) {
        return Ok(false);
    }
    let roots = &active.selected_roots;
    let (chosen, binding) = match role {
        "data" => (&active.operation.locations.data, &roots.data),
        "state" => (&active.operation.locations.state, &roots.state),
        "cache" => (&active.operation.locations.cache, &roots.cache),
        "logs" => (&active.operation.locations.logs, &roots.logs),
        _ => return Ok(false),
    };
    let live = root(path, &mut Vec::new())?;
    Ok(Path::new(chosen) == path
        && matches!(live, RootObservation::Present { .. })
        && binding_root(binding).matches_live(&live))
}

/// Whether the state folder of the unfinished placement holds nothing but what
/// setup writes there before it publishes: its receipts, the earlier package's
/// inventory and the recorded sign-in choice. Anything else, at any depth, or
/// anything that does not read as that record, is not setup's to reuse.
pub(super) fn holds_only_setup_records(pointer: &Path, state: &Path) -> Result<bool> {
    let Some((active, _)) = read_active(pointer)? else {
        return Ok(false);
    };
    let Target::Place { publication } = &active.target else {
        return Ok(false);
    };
    for entry in std::fs::read_dir(state)? {
        let entry = entry?;
        let path = entry.path();
        let verified = match entry.file_name().to_str() {
            Some("login") => files::no_links(&path)
                .and_then(|()| files::owned_folder(&path))
                .and_then(|()| {
                    airk_installer::service_manager::holds_only_login_choice(
                        &path,
                        &publication.candidate.record.install_id.to_string(),
                    )
                }),
            Some("setup") => holds_only_receipts(pointer, &active, &path),
            _ => Ok(false),
        };
        if !verified.unwrap_or(false) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn holds_only_receipts(pointer: &Path, active: &ActiveSetup, setup: &Path) -> Result<bool> {
    use airk_core::install_record::{
        MAX_SETUP_RECEIPT_BYTES, payload_inventory::MAX_INVENTORY_BYTES,
    };
    files::no_links(setup)?;
    let root = OpenedDirectory::open(setup)?;
    for entry in std::fs::read_dir(setup)? {
        let name = entry?.file_name();
        let name = name.to_str().context("not a setup record")?;
        if !matches!(name, "failures" | "prior-inventories") {
            let bytes =
                airk_ipc::private_record::read_private_at(&root, name, MAX_SETUP_RECEIPT_BYTES)?
                    .context("not a setup record")?;
            if !verify_receipt_file(name, &bytes, false, |receipt| {
                receipt_has_owner(pointer, active, receipt)
            })? {
                return Ok(false);
            }
            continue;
        }
        let folder = root.open_child(OsStr::new(name))?;
        let limit = if name == "failures" {
            MAX_SETUP_RECEIPT_BYTES
        } else {
            MAX_INVENTORY_BYTES
        };
        for entry in std::fs::read_dir(setup.join(name))? {
            let saved = entry?.file_name();
            let saved = saved.to_str().context("not a setup record")?;
            let bytes = airk_ipc::private_record::read_private_at(&folder, saved, limit)?
                .context("not a setup record")?;
            let known = if name == "failures" {
                verify_receipt_file(saved, &bytes, true, |receipt| {
                    receipt_has_owner(pointer, active, receipt)
                })?
            } else {
                let Ok(id) = saved.strip_suffix(".json").unwrap_or_default().parse() else {
                    return Ok(false);
                };
                let digest = files::digest_bytes(&bytes);
                setup_record_owner(pointer, active, id, |owner| {
                    let Target::Place { publication } = &owner.target else {
                        return Ok(false);
                    };
                    let Some(prior) = &publication.prior else {
                        return Ok(false);
                    };
                    Ok(replacement_inventory(pointer, prior)? == Some(digest))
                })?
            };
            if !known {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub(super) fn verify_receipt_file(
    name: &str,
    bytes: &[u8],
    archived_failure: bool,
    owned: impl FnOnce(&SetupReceipt) -> Result<bool>,
) -> Result<bool> {
    let receipt = SetupReceipt::decode(bytes).map_err(refusal)?;
    let exact_name = if archived_failure {
        receipt.closed
            && receipt.failure.is_some()
            && name
                == format!(
                    "{}-{}.json",
                    receipt.operation_id,
                    files::digest_bytes(bytes)
                )
    } else {
        name == format!("{}.json", receipt.operation_id)
    };
    if !exact_name {
        return Ok(false);
    }
    owned(&receipt)
}

pub(super) fn receipt_has_owner(
    pointer: &Path,
    active: &ActiveSetup,
    receipt: &SetupReceipt,
) -> Result<bool> {
    setup_record_owner(pointer, active, receipt.operation_id, |owner| {
        Ok(receipt_matches_owner(owner, receipt))
    })
}

pub(super) fn receipt_matches_owner(owner: &ActiveSetup, receipt: &SetupReceipt) -> bool {
    receipt.operation_id == owner.operation.operation_id
        && receipt.operation_sha256 == owner.operation_sha256
        && receipt.kind == owner.operation.kind
        && receipt.expires_unix_ms == owner.operation.expires_unix_ms
}

/// Older records can stay in a reused state folder only when the private
/// takeover archive holds their original operation and binds the same folder.
fn setup_record_owner(
    pointer: &Path,
    active: &ActiveSetup,
    id: Incarnation,
    matches_record: impl Fn(&ActiveSetup) -> Result<bool>,
) -> Result<bool> {
    if id == active.operation.operation_id {
        return matches_record(active);
    }
    let state_root = binding_root(&active.selected_roots.state);
    if !matches!(state_root, RootObservation::Present { .. }) {
        return Ok(false);
    }
    let parent = pointer.parent().context("pointer parent")?;
    let authority = OpenedDirectory::open(parent)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let authority_identity = native(&authority)?;
    let open = |parent: &OpenedDirectory, name: &str| -> Result<Option<OpenedDirectory>> {
        match parent.open_child(OsStr::new(name)) {
            Ok(folder) => {
                airk_ipc::endpoint::require_private_directory_handle(folder.as_file())?;
                Ok(Some(folder))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    };
    let Some(history) = open(&authority, "setup-history")? else {
        return Ok(false);
    };
    let Some(superseded) = open(&history, "superseded")? else {
        return Ok(false);
    };
    let prefix = format!("{id}-");
    for entry in std::fs::read_dir(parent.join("setup-history").join("superseded"))? {
        let name = entry?.file_name();
        let Some(name) = name.to_str().filter(|name| name.starts_with(&prefix)) else {
            continue;
        };
        let bytes =
            airk_ipc::private_record::read_private_at(&superseded, name, MAX_RECOVERY_BYTES)?
                .context("superseded setup owner missing")?;
        let owner: ActiveSetup = serde_json::from_slice(&bytes)?;
        validate_active(&owner)?;
        ensure!(
            owner.operation.operation_id == id
                && name == format!("{id}-{}.json", files::digest_bytes(&bytes))
                && canonical(&owner) == bytes
                && owner.authority_root.matches_live(&authority_identity)
                && owner.stage != Stage::Settled,
            "setup_owner_refused: superseded setup owner changed"
        );
        if owner.operation.locations.state == active.operation.locations.state
            && binding_root(&owner.selected_roots.state).matches_live(&state_root)
            && matches_record(&owner)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The version an unfinished placement was installing.
pub(super) fn unfinished_version(pointer: &Path) -> Result<Option<String>> {
    Ok(
        read_active(pointer)?.and_then(|(active, _)| match active.target {
            Target::Place { publication } => Some(publication.candidate.record.version),
            Target::Remove { .. } => None,
        }),
    )
}

/// Copy an abandoned owner to the archive and leave it in place. Returns its
/// exact bytes, which the admission that replaces it checks again.
pub(super) fn archive_abandoned(
    pointer: &Path,
    operation: &SetupOperation,
    now_unix_ms: u64,
) -> Result<Option<(Abandoned, Vec<u8>)>> {
    let Some((abandoned, bytes)) = abandoned_owner(pointer, operation, now_unix_ms)? else {
        return Ok(None);
    };
    let folder = pointer.parent().context("pointer parent")?;
    let authority = OpenedDirectory::open(folder)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let active: ActiveSetup = serde_json::from_slice(&bytes)?;
    ensure!(
        active.authority_root.matches_live(&native(&authority)?),
        "setup_owner_refused: authority changed"
    );
    let history = private_child(&authority, "setup-history")?;
    let superseded = private_child(&history, "superseded")?;
    let name = format!(
        "{}-{}.json",
        abandoned.operation_id,
        files::digest_bytes(&bytes)
    );
    match airk_ipc::private_record::read_private_at(&superseded, &name, MAX_RECOVERY_BYTES)? {
        Some(previous) => ensure!(
            previous == bytes,
            "setup_owner_refused: superseded archive changed"
        ),
        None => {
            airk_ipc::private_record::write_private_at(
                &superseded,
                &name,
                &bytes,
                MAX_RECOVERY_BYTES,
                false,
            )?;
            superseded.sync_all()?;
        }
    }
    Ok(Some((abandoned, bytes)))
}

/// A published candidate may start while its own completing setup holds the
/// installation lock. All other starts retain that lock through readiness.
pub(super) fn startup_allowed(pointer: &Path, control: &Path) -> Result<bool> {
    let folder = pointer.parent().context("pointer parent")?;
    if let Some(reset) = super::settings_reset::Pending::load(pointer)? {
        reset.require_admitted(read_active(pointer)?.as_ref().map(|(active, _)| active))?;
    }
    let Some(bytes) = optional(&folder.join(ACTIVE_FILE), MAX_RECOVERY_BYTES)? else {
        return Ok(false);
    };
    let active: ActiveSetup = serde_json::from_slice(&bytes)?;
    validate_active(&active)?;
    ensure!(
        canonical(&active) == bytes,
        "setup_owner_refused: noncanonical active owner"
    );
    let authority = OpenedDirectory::open(folder)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let mut owner = Owner {
        active,
        authority,
        folder: folder.to_owned(),
        held: Vec::new(),
    };
    owner.revalidate()?;
    if owner.active.stage == Stage::Settled {
        let receipt = files::read_receipt(
            Path::new(&owner.active.operation.locations.state),
            &owner.active.operation.operation_id,
        )?
        .context("setup_owner_refused: settled owner receipt missing")?;
        owner
            .active
            .validate_settlement(&receipt)
            .map_err(refusal)?;
        owner.existing(pointer)?;
        return Ok(false);
    }
    if owner.active.stage == Stage::PairPublished
        && owner.unsettled_completion_receipt(pointer)?.is_some()
    {
        return Ok(false);
    }
    if let Some(refusal) = owner.active.start_refusal() {
        bail!(refusal);
    }
    let candidate = owner.candidate()?;
    in_place::require_start_state(&candidate.record)?;
    let (own_path, own_digest) = super::own_image()?;
    ensure!(
        owner
            .active
            .candidate_start_allowed(candidate.record.install_id, own_digest)
            && super::canonical_or_same(control)
                == super::canonical_or_same(Path::new(&candidate.record.locations.state))
            && own_path
                == super::canonical_or_same(
                    &Path::new(&candidate.record.locations.program)
                        .join(&candidate.record.executables.airk.path)
                ),
        "installation_in_progress: only the exact published candidate may start. {}",
        owner.active.unfinished_guidance()
    );
    let actual = owner
        .existing(pointer)?
        .context("candidate installation missing")?;
    ensure!(
        actual.pointer == candidate.pointer && actual.record == candidate.record,
        "setup_owner_refused: published candidate changed"
    );
    super::verify_existing(pointer)?;
    super::inno::require_start_custody(candidate)?;
    Ok(true)
}

pub(super) fn completed_for(pointer: &Path, operation: &SetupOperation) -> Result<ActiveSetup> {
    let folder = pointer.parent().context("pointer parent")?;
    let bytes = optional(&folder.join(ACTIVE_FILE), MAX_RECOVERY_BYTES)?
        .context("setup_owner_refused: completed active owner missing")?;
    let active = ActiveSetup::decode(&bytes, operation).map_err(refusal)?;
    ensure!(
        active.stage == Stage::Settled,
        "setup_owner_refused: setup has not settled"
    );
    let authority = OpenedDirectory::open(folder)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let mut owner = Owner {
        active,
        authority,
        folder: folder.to_owned(),
        held: Vec::new(),
    };
    owner.revalidate()?;
    owner.existing(pointer)?;
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?
    .context("setup_owner_refused: completed receipt missing")?;
    ensure!(
        receipt.failure.is_none(),
        "setup_owner_refused: setup failed"
    );
    owner
        .active
        .validate_settlement(&receipt)
        .map_err(refusal)?;
    Ok(owner.active)
}

fn refusal(error: airk_core::install_record::Refusal) -> anyhow::Error {
    anyhow::anyhow!("setup_owner_refused: {}", error.code())
}

fn image(installed: &Installed) -> InstallationImage {
    InstallationImage {
        pointer: installed.pointer.clone(),
        record: installed.record.clone(),
    }
}

pub(super) fn native(directory: &OpenedDirectory) -> Result<RootIdentity> {
    Ok(match directory.identity()? {
        ObjectIdentity::Windows {
            volume_serial,
            file_id,
        } => RootIdentity::Windows {
            volume_serial,
            file_id: file_id.iter().map(|byte| format!("{byte:02x}")).collect(),
        },
        ObjectIdentity::Unix { device, inode } => RootIdentity::Unix { device, inode },
    })
}

fn root(path: &Path, held: &mut Vec<OpenedDirectory>) -> Result<RootObservation> {
    observe_root(path, held, &mut DirectoryHandles::default())
}

fn observe_root(
    path: &Path,
    held: &mut Vec<OpenedDirectory>,
    handles: &mut DirectoryHandles,
) -> Result<RootObservation> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(RootObservation::Absent),
        Err(error) => Err(error.into()),
        Ok(_) => {
            let pin = handles.open(path)?;
            airk_ipc::endpoint::require_private_directory_handle(pin.as_file())?;
            let observed = RootObservation::Present {
                identity: native(&pin)?,
            };
            held.push(pin);
            Ok(observed)
        }
    }
}

pub(super) fn snapshot(
    locations: &Locations,
    held: &mut Vec<OpenedDirectory>,
) -> Result<RootSnapshot> {
    snapshot_with_handles(locations, held, &mut DirectoryHandles::default())
}

fn snapshot_with_handles(
    locations: &Locations,
    held: &mut Vec<OpenedDirectory>,
    handles: &mut DirectoryHandles,
) -> Result<RootSnapshot> {
    Ok(RootSnapshot {
        program: observe_root(Path::new(&locations.program), held, handles)?,
        retained: RetainedRoots {
            data: observe_root(Path::new(&locations.data), held, handles)?,
            state: observe_root(Path::new(&locations.state), held, handles)?,
            cache: observe_root(Path::new(&locations.cache), held, handles)?,
            logs: observe_root(Path::new(&locations.logs), held, handles)?,
        },
    })
}

pub(super) fn admission_roots(locations: &Locations) -> Result<RootSnapshot> {
    snapshot(locations, &mut Vec::new())
}

pub(super) fn owns_control(pointer: &Path, control: &Path) -> Result<Option<bool>> {
    let folder = pointer.parent().context("pointer parent")?;
    let Some(bytes) = optional(&folder.join(ACTIVE_FILE), MAX_RECOVERY_BYTES)? else {
        return Ok(None);
    };
    let active: ActiveSetup = serde_json::from_slice(&bytes)?;
    validate_active(&active)?;
    ensure!(
        canonical(&active) == bytes,
        "setup_owner_refused: noncanonical active owner"
    );
    let root = super::canonical_or_same(control);
    let selected = super::canonical_or_same(Path::new(&active.operation.locations.state));
    let prior = match &active.target {
        Target::Place { publication } => publication
            .prior
            .as_ref()
            .map(|image| super::canonical_or_same(Path::new(&image.record.locations.state))),
        _ => None,
    };
    Ok(Some(
        root == selected || prior.as_ref().is_some_and(|prior| prior == &root),
    ))
}

fn bindings(roots: &RootSnapshot) -> RootBindings {
    let binding = |initial: &RootObservation| RootBinding {
        initial: initial.clone(),
        created: None,
    };
    RootBindings {
        program: binding(&roots.program),
        data: binding(&roots.retained.data),
        state: binding(&roots.retained.state),
        cache: binding(&roots.retained.cache),
        logs: binding(&roots.retained.logs),
        program_replacement: None,
    }
}

pub(super) fn optional(path: &Path, limit: usize) -> Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(_) => files::read_bounded(path, limit, true).map(Some),
    }
}

pub(super) fn archive_settled(
    authority: &OpenedDirectory,
    active: &ActiveSetup,
    bytes: &[u8],
) -> Result<()> {
    retain_settled(authority, active, bytes)?;
    airk_ipc::private_record::remove_private_at(authority, ACTIVE_FILE, bytes)?;
    authority.sync_all()?;
    Ok(())
}

fn retain_settled(authority: &OpenedDirectory, active: &ActiveSetup, bytes: &[u8]) -> Result<()> {
    ensure!(
        active.stage == Stage::Settled,
        "setup owner has not settled"
    );
    let history = private_child(authority, "setup-history")?;
    airk_ipc::endpoint::require_private_directory_handle(history.as_file())?;
    let name = format!("{}.json", active.operation.operation_id);
    if let Some(previous) =
        airk_ipc::private_record::read_private_at(&history, &name, MAX_RECOVERY_BYTES)?
    {
        ensure!(
            previous == bytes,
            "setup_owner_refused: completed history changed"
        );
    } else {
        airk_ipc::private_record::write_private_at(
            &history,
            &name,
            bytes,
            MAX_RECOVERY_BYTES,
            false,
        )?;
        history.sync_all()?;
    }
    Ok(())
}

/// Retain a settled removal for a separate install without relying on
/// the original roots or their receipts.
pub(super) struct DetachedRemoval {
    active: ActiveSetup,
    bytes: Vec<u8>,
    authority: OpenedDirectory,
    missing_kept_state: bool,
}

impl DetachedRemoval {
    pub(super) fn find(pointer: &Path, operation: &SetupOperation) -> Result<Option<Self>> {
        use airk_core::install_record::OperationKind;
        if operation.kind != OperationKind::Install
            || optional(pointer, MAX_POINTER_BYTES)?.is_some()
        {
            return Ok(None);
        }
        let Some((active, bytes)) = read_active(pointer)? else {
            return Ok(None);
        };
        if active.stage != Stage::Settled
            || !matches!(active.target, Target::Remove { .. })
            || active.operation.operation_id == operation.operation_id
        {
            return Ok(None);
        }
        let original = &active.operation.locations;
        let uses_removal = if plan::purges(active.operation.kind, &active.operation.options) {
            // Reusing a purged program folder can require proof from the
            // original receipt to clear the Inno handoff and directories.
            original.program == operation.locations.program
        } else {
            airk_ipc::install_reader::same_retained_locations(original, &operation.locations)
        };
        let missing_kept_state = uses_removal && settled_keep_data_absent(&active)?;
        let portable_keep = active.kept_installation().is_some_and(|kept| {
            kept.installation.record.installed_by.installer
                == airk_core::install_record::Installer::Portable
        });
        if uses_removal && !missing_kept_state && !portable_keep {
            return Ok(None);
        }
        if missing_kept_state {
            Owner::observe_record(pointer, active.clone())?.verify_settled_for_setup(pointer)?;
        }
        let authority = OpenedDirectory::open(pointer.parent().context("install pointer parent")?)?;
        airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
        ensure!(
            active.authority_root.matches_live(&native(&authority)?),
            "setup_owner_refused: authority changed"
        );
        Ok(Some(Self {
            active,
            bytes,
            authority,
            missing_kept_state,
        }))
    }

    pub(super) fn kept_locations(&self) -> Option<&Locations> {
        (!self.missing_kept_state
            && !plan::purges(self.active.operation.kind, &self.active.operation.options))
        .then_some(&self.active.operation.locations)
    }

    pub(super) fn protect_kept_roots(&self, locations: &Locations) -> Result<()> {
        let Some(kept) = self.kept_locations() else {
            return Ok(());
        };
        let canonical = airk_process::user_folders::canonical_location;
        let kept = kept.retained_paths().map(|path| {
            let path = Path::new(path);
            (path, canonical(path).ok())
        });
        for (role, path) in plan::roles(locations) {
            let resolved = canonical(&path).ok();
            for (original, original_resolved) in &kept {
                ensure!(
                    !plan::related(&path, original, cfg!(windows))
                        && !resolved
                            .as_ref()
                            .zip(original_resolved.as_ref())
                            .is_some_and(|(selected, original)| plan::related(
                                selected,
                                original,
                                cfg!(windows)
                            )),
                    "location_refused: {role} location {} overlaps the kept folder {}; choose separate locations to start fresh",
                    path.display(),
                    original.display()
                );
            }
        }
        Ok(())
    }

    /// Flush history while the settled removal still protects its roots.
    pub(super) fn retain_for_admission(&self, pointer: &Path) -> Result<()> {
        ensure!(
            optional(pointer, MAX_POINTER_BYTES)?.is_none(),
            "setup_owner_refused: an installation appeared before admission"
        );
        ensure!(
            airk_ipc::private_record::read_private_at(
                &self.authority,
                ACTIVE_FILE,
                MAX_RECOVERY_BYTES,
            )?
            .as_deref()
                == Some(self.bytes.as_slice()),
            "setup_owner_refused: settled removal changed before admission"
        );
        retain_settled(&self.authority, &self.active, &self.bytes)?;
        self.authority.sync_all()?;
        Ok(())
    }
}

/// The owner of an earlier operation that an admission may replace.
pub(super) struct EarlierOwner<'a> {
    pub kept: Option<&'a KeptRemoval>,
    pub detached: Option<&'a DetachedRemoval>,
    /// The archived bytes of an abandoned setup that is still the owner.
    pub superseded: Option<&'a [u8]>,
}

pub(super) struct KeptRemoval {
    pub owner: Owner,
    pub notices: Vec<super::Leftover>,
    /// The names of indexes in an older format.
    pub old_indexes: Vec<String>,
    /// The names of missing or unreadable indexes to rebuild automatically.
    pub rebuild_indexes: Vec<String>,
    record: airk_ipc::install_reader::KeepRecord,
}

impl KeptRemoval {
    pub(super) fn is_active(&self) -> bool {
        self.record.is_active()
    }

    fn require_roots(owner: &Owner, selected: &RetainedRoots) -> Result<()> {
        let kept = owner
            .active
            .kept_installation()
            .context("keep-data owner missing")?;
        let paths = &owner.active.operation.locations;
        for (role, path, expected, observed, expendable) in [
            ("data", &paths.data, &kept.roots.data, &selected.data, false),
            (
                "state",
                &paths.state,
                &kept.roots.state,
                &selected.state,
                false,
            ),
            (
                "cache",
                &paths.cache,
                &kept.roots.cache,
                &selected.cache,
                true,
            ),
            ("logs", &paths.logs, &kept.roots.logs, &selected.logs, true),
        ] {
            if role == "data"
                && *observed == RootObservation::Absent
                && kept.roots.state.matches_live(&selected.state)
            {
                bail!(
                    "kept_data_unverified: the original data folder at {path} is missing. Restore the original folder and retry setup. To start fresh, move the retained state folder at {} aside. Also move the cache folder at {} and the logs folder at {} aside if they exist. Then retry Setup with the same locations. This loses your saved settings.",
                    paths.state,
                    paths.cache,
                    paths.logs
                );
            }
            ensure!(
                expected.matches_live(observed)
                    || (expendable && *observed == RootObservation::Absent),
                "kept_data_unverified: the original {role} folder at {path} is missing or changed. Restore the original {role} folder at {path} and retry setup"
            );
        }
        Ok(())
    }

    fn verify_for_admission(
        &self,
        pointer: &Path,
        authority: &OpenedDirectory,
        selected: &RootSnapshot,
    ) -> Result<()> {
        Self::require_roots(&self.owner, &selected.retained)?;
        self.record.verify(authority)?;
        self.owner.settled_receipt(pointer)?;
        self.owner.require_kept_program_clean()?;
        if self.is_active() {
            retain_settled(
                authority,
                &self.owner.active,
                &canonical(&self.owner.active),
            )?;
        }
        Ok(())
    }
}

pub(super) fn read_active(pointer: &Path) -> Result<Option<(ActiveSetup, Vec<u8>)>> {
    let Some(bytes) = optional(&pointer.with_file_name(ACTIVE_FILE), MAX_RECOVERY_BYTES)? else {
        return Ok(None);
    };
    let active: ActiveSetup = serde_json::from_slice(&bytes)?;
    validate_active(&active)?;
    ensure!(
        canonical(&active) == bytes,
        "setup_owner_refused: noncanonical active owner"
    );
    Ok(Some((active, bytes)))
}

pub(super) fn has_stage_owner(pointer: &Path, operation: &SetupOperation) -> Result<bool> {
    if read_active(pointer)?
        .is_some_and(|(active, _)| active.operation.operation_id == operation.operation_id)
        || files::read_receipt(
            Path::new(&operation.locations.state),
            &operation.operation_id,
        )?
        .is_some()
    {
        return Ok(true);
    }
    let history = pointer
        .parent()
        .context("authority parent missing")?
        .join("setup-history");
    Ok(optional(
        &history.join(format!("{}.json", operation.operation_id)),
        MAX_RECOVERY_BYTES,
    )?
    .is_some())
}

pub(super) struct Owner {
    pub active: ActiveSetup,
    authority: OpenedDirectory,
    folder: PathBuf,
    // Windows retains all selected names during effects. Unix retains objects;
    // rooted mutation adapters must still use these descriptors.
    held: Vec<OpenedDirectory>,
}

/// The original settled purge can leave unrelated files in its bound data
/// directory. The next install can use that directory without adopting them.
pub(super) fn purged_data_root(
    pointer: &Path,
    operation: &SetupOperation,
) -> Result<Option<RootIdentity>> {
    if operation.kind != airk_core::install_record::OperationKind::Install
        || optional(pointer, MAX_POINTER_BYTES)?.is_some()
    {
        return Ok(None);
    }
    let Some(owner) = Owner::observe_where(pointer, |active| {
        active.stage == Stage::Settled
            && matches!(active.target, Target::Remove { .. })
            && plan::purges(active.operation.kind, &active.operation.options)
            && active.operation.locations.data == operation.locations.data
    })?
    else {
        return Ok(None);
    };
    owner.verify_settled_for_setup(pointer)?;
    Ok(match &owner.active.selected_roots.data.initial {
        RootObservation::Present { identity } => Some(identity.clone()),
        RootObservation::Absent => None,
    })
}

fn settled_keep_data_absent(active: &ActiveSetup) -> Result<bool> {
    let locations = &active.operation.locations;
    Ok(active.kept_installation().is_some()
        && root(Path::new(&locations.data), &mut Vec::new())? == RootObservation::Absent
        && root(Path::new(&locations.state), &mut Vec::new())? == RootObservation::Absent)
}

impl Owner {
    pub fn observe(pointer: &Path) -> Result<Option<Self>> {
        Self::observe_where(pointer, |_| true)
    }

    pub(super) fn observe_unsettled(pointer: &Path) -> Result<Option<Self>> {
        Self::observe_where(pointer, |active| active.stage != Stage::Settled)
    }

    #[cfg(windows)]
    pub fn settled_inno_removal(pointer: &Path, program: &str) -> Result<Option<Self>> {
        Self::observe_where(pointer, |active| {
            active.stage == Stage::Settled
                && active.operation.locations.program == program
                && matches!(&active.target, Target::Remove { installation }
                    if installation.record.installed_by.installer
                        == airk_core::install_record::Installer::Inno)
        })
        .with_context(|| format!(
            "retired_installation_unverified: the original uninstall locations or custody for {program} changed. Restore the original state location and its setup receipts before retrying"
        ))
    }

    /// Verify the data that a settled uninstall kept in these locations. An
    /// abandoned setup of another operation does not hide it.
    pub fn kept_removal(
        pointer: &Path,
        operation: &SetupOperation,
        now_unix_ms: u64,
        before_changes: bool,
    ) -> Result<Option<KeptRemoval>> {
        use airk_core::install_record::{IndexDeletion, Installer, OperationKind, RECORD_SCHEMA};
        use airk_ipc::install_reader::matching_keep;
        if operation.kind != OperationKind::Install
            || operation.options.delete_indexes != IndexDeletion::Keep
            || operation.requested_by != "inno"
            || optional(pointer, MAX_POINTER_BYTES)?.is_some()
        {
            return Ok(None);
        }
        let active = read_active(pointer)?.map(|(active, _)| active);
        if active
            .as_ref()
            .is_some_and(|owner| owner.operation.operation_id == operation.operation_id)
        {
            return Ok(None);
        }
        let active = if active
            .as_ref()
            .is_some_and(|owner| owner.stage != Stage::Settled)
            && abandoned_owner(pointer, operation, now_unix_ms)?.is_some()
        {
            None
        } else {
            active
        };
        let Some(record) = matching_keep(pointer, &operation.locations, active.as_ref())? else {
            return Ok(None);
        };
        ensure!(
            record.active.operation.operation_id != operation.operation_id,
            "kept_data_unverified: setup reuses an archived removal operation ID"
        );
        let owner = Self::observe_record(pointer, record.active.clone())
            .context("kept_data_unverified: the settled uninstall or its original roots changed")?;
        if settled_keep_data_absent(&owner.active)? {
            owner.verify_settled_for_setup(pointer)?;
            return Ok(None);
        }
        KeptRemoval::require_roots(&owner, &admission_roots(&operation.locations)?.retained)?;
        let kept = owner
            .active
            .kept_installation()
            .context("keep-data owner missing")?;
        let receipt = owner.settled_receipt(pointer)?;
        kept.validate_completion(&receipt)
            .map_err(refusal)
            .context("kept_data_unverified: the kept uninstall receipt is inconsistent")?;
        let old = &kept.installation.record;
        ensure!(
            old.installed_by.installer == Installer::Inno
                && old.schema == RECORD_SCHEMA
                && old.contracts.state == super::STATE_CONTRACT,
            "kept_data_format_unsupported: {:?} record {} and state {}; Windows Setup requires an Inno record {RECORD_SCHEMA} and {}",
            old.installed_by.installer,
            old.schema,
            old.contracts.state,
            super::STATE_CONTRACT
        );
        // On same-location Inno setup, the retired program is checked and
        // cleared by the native wrapper owner before this Keep is admitted.
        #[cfg(windows)]
        let cleanable = operation.requested_by == "inno"
            && operation.locations.program == owner.active.operation.locations.program
            && super::inno::reusable_program(pointer, &owner)?.is_some();
        #[cfg(not(windows))]
        let cleanable = false;
        if !cleanable {
            owner.require_kept_program_clean()?;
        }
        let (notices, old_indexes, rebuild_indexes) = super::in_place::verify_kept_state(
            Path::new(&operation.locations.state),
            Path::new(&operation.locations.data),
            before_changes,
        )?;
        Ok(Some(KeptRemoval {
            owner,
            record,
            notices,
            old_indexes,
            rebuild_indexes,
        }))
    }

    fn require_kept_program_clean(&self) -> Result<()> {
        let Some(_program_pin) = self.pinned_root("program")? else {
            return Ok(());
        };
        let program = Path::new(&self.active.operation.locations.program);
        let files = files::list_files(program).with_context(|| {
            format!(
                "kept_program_cleanup_incomplete: cannot verify cleanup in {}",
                program.display()
            )
        })?;
        ensure!(
            files.is_empty(),
            "kept_program_cleanup_incomplete: files remain in {}; finish the original program cleanup before setup",
            program.display()
        );
        Ok(())
    }

    fn observe_where(
        pointer: &Path,
        select: impl FnOnce(&ActiveSetup) -> bool,
    ) -> Result<Option<Self>> {
        let Some((active, _)) = read_active(pointer)? else {
            return Ok(None);
        };
        if !select(&active) {
            return Ok(None);
        }
        Self::observe_record(pointer, active).map(Some)
    }

    fn observe_record(pointer: &Path, active: ActiveSetup) -> Result<Self> {
        let folder = pointer.parent().context("install pointer parent")?;
        let authority = OpenedDirectory::open(folder)?;
        airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
        let mut owner = Self {
            active,
            authority,
            folder: folder.to_owned(),
            held: Vec::new(),
        };
        owner.revalidate()?;
        Ok(owner)
    }

    pub fn load(pointer: &Path, operation: &SetupOperation) -> Result<Option<Self>> {
        Self::load_for_operation(pointer, operation, true)
    }

    /// A Unix replacement leaves any settled owner intact until staging is ready.
    pub(super) fn observe_replacement(
        pointer: &Path,
        operation: &SetupOperation,
    ) -> Result<Option<Self>> {
        Self::load_for_operation(pointer, operation, false)
    }

    fn load_for_operation(
        pointer: &Path,
        operation: &SetupOperation,
        archive: bool,
    ) -> Result<Option<Self>> {
        if !plan::removes(operation.kind)
            && let Some((active, bytes)) = read_active(pointer)?
            && active.stage == Stage::Settled
            && matches!(active.target, Target::Place { .. })
        {
            let folder = pointer.parent().context("install pointer parent")?;
            let authority = OpenedDirectory::open(folder)?;
            airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
            ensure!(
                active.authority_root.matches_live(&native(&authority)?),
                "setup_owner_refused: authority directory name was rebound"
            );
            verify_settled_placement_roots(&active)?;
            if settled_predecessor(&active).is_none() {
                let state = Path::new(&active.operation.locations.state);
                let receipt = files::read_receipt(state, &active.operation.operation_id)?
                    .context("settled setup receipt is missing")?;
                active.validate_settlement(&receipt).map_err(refusal)?;
            }
            if archive {
                archive_settled(&authority, &active, &bytes)?;
            }
            return Ok(None);
        }
        let Some(mut owner) = Self::observe(pointer)? else {
            return Ok(None);
        };
        if owner.active.operation != *operation
            && let Some(receipt) = owner.unsettled_completion_receipt(pointer)?
        {
            if archive {
                owner.settle(&receipt)?;
            } else {
                return Ok(None);
            }
        }
        if owner.active.stage == Stage::Settled {
            let bytes = canonical(&owner.active);
            owner.verify_settled_for_setup(pointer)?;
            if archive {
                archive_settled(&owner.authority, &owner.active, &bytes)?;
            }
            return Ok(None);
        }
        owner
            .active
            .admit_same_operation(operation)
            .map_err(|_| owner.unfinished_refusal())?;
        Ok(Some(owner))
    }

    pub(super) fn unfinished_guidance(&self) -> String {
        #[cfg(windows)]
        if self.active.operation.requested_by == "inno"
            && plan::removes(self.active.operation.kind)
            && let Ok(Some(command)) =
                super::inno::retained_removal_command(&self.folder.join("current.json"), self)
        {
            return format!(
                "AIRK uninstall {} is not finished. {} If the uninstaller is still running, wait for it to finish. To continue the saved removal, paste this command into PowerShell.\n{command}\nWait until the uninstaller has finished, then run Setup again.",
                self.active.operation.operation_id,
                self.active.saved_scope()
            );
        }
        #[cfg(unix)]
        if self.active.operation.requested_by == "airkctl"
            && plan::removes(self.active.operation.kind)
            && !self.active.is_portable_registration()
        {
            let saved = &self.active;
            let continuation = super::removal_copies::retained_unix_command(
                &self.folder.join("current.json"),
                saved,
            );
            let scope = saved.saved_scope();
            let id = saved.operation.operation_id;
            let location = if super::removal_copies::newer_macos_removal(saved) {
                " from the folder containing Install AIRK.command in the current signed AIRK disk image"
            } else {
                ""
            };
            return match continuation {
                Ok(Some(command)) => format!(
                    "AIRK uninstall {id} is not finished. {scope} Close any open AIRK sessions, then run this command{location} to continue the saved removal.\n{command}\nWhen it finishes successfully, run Setup again."
                ),
                Ok(None) => format!(
                    "AIRK uninstall {id} is not finished. {scope} Restore the private airk-setup-{id} recovery folder under this user's temporary directory, or under {} if it was created there, then reopen Setup for the recovery command.",
                    self.folder.join("removal-operations").display()
                ),
                Err(error) => format!(
                    "AIRK uninstall {id} is not finished. {scope} The original recovery files could not be verified: {error:#}. Restore the original private airk-setup-{id} recovery folder before reopening Setup."
                ),
            };
        }
        self.active.unfinished_guidance()
    }

    pub(super) fn unfinished_refusal(&self) -> anyhow::Error {
        let guidance = format!(
            "installation_in_progress: operation {} still owns setup. {}",
            self.active.operation.operation_id,
            self.unfinished_guidance(),
        );
        #[cfg(windows)]
        if self.active.operation.requested_by == "inno"
            && !plan::removes(self.active.operation.kind)
            && let Ok(Some((request, _))) = super::inno::retained_request(
                &self.folder.join("current.json"),
                &self.active.operation,
            )
        {
            return anyhow::anyhow!(
                "{guidance} The verified original request is at {}.",
                request.display()
            );
        }
        anyhow::anyhow!("{guidance}")
    }

    pub fn admit(
        pointer: &Path,
        operation: &SetupOperation,
        admitted_unix_ms: u64,
        prior: Option<&Installed>,
        candidate: Option<InstallationImage>,
        expected_roots: Option<&RootSnapshot>,
        earlier: Option<EarlierOwner<'_>>,
    ) -> Result<Self> {
        let folder = pointer
            .parent()
            .context("install pointer parent")?
            .to_owned();
        let authority = OpenedDirectory::open(&folder)?;
        airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
        let mut held = Vec::new();
        let selected = snapshot(&operation.locations, &mut held)?;
        ensure!(
            expected_roots.is_none_or(|expected| expected == &selected),
            "setup_owner_refused: selected roots changed during admission"
        );
        let prior_roots = if !plan::removes(operation.kind) {
            prior
                .map(|installed| snapshot(&installed.record.locations, &mut held))
                .transpose()?
        } else {
            None
        };
        let target = if plan::removes(operation.kind) {
            Target::Remove {
                installation: Box::new(image(prior.context(
                    "removal_ownership_unproven: no installation or active original proof",
                )?)),
            }
        } else {
            Target::Place {
                publication: Box::new(PublicationReceipt {
                    schema: airk_core::install_record::setup_recovery::PUBLICATION_SCHEMA.into(),
                    operation_id: operation.operation_id,
                    operation_sha256: files::digest_bytes(&canonical(operation)),
                    payload_inventory_sha256: operation.payload_inventory_sha256,
                    prior: prior.map(image),
                    candidate: candidate.context("candidate installation missing")?,
                }),
            }
        };
        let active = ActiveSetup {
            schema: ACTIVE_SCHEMA.into(),
            sequence: 1,
            operation_sha256: files::digest_bytes(&canonical(operation)),
            operation: operation.clone(),
            admitted_unix_ms,
            authority_root: native(&authority)?,
            target,
            selected_roots: bindings(&selected),
            prior_roots,
            stage: Stage::Admitted,
        };
        validate_active(&active)?;
        let owner = Self {
            active,
            authority,
            folder,
            held,
        };
        let mut replace = false;
        if let Some(EarlierOwner {
            kept,
            detached,
            superseded,
        }) = earlier
        {
            if let Some(superseded) = superseded {
                ensure!(
                    optional(&owner.folder.join(ACTIVE_FILE), MAX_RECOVERY_BYTES)?.as_deref()
                        == Some(superseded),
                    "setup_owner_refused: the earlier setup changed before admission"
                );
                replace = true;
            }
            if let Some(kept) = kept {
                kept.verify_for_admission(pointer, &owner.authority, &selected)?;
                replace = kept.is_active();
            }
            if let Some(detached) = detached {
                ensure!(
                    detached
                        .active
                        .authority_root
                        .matches_live(&owner.active.authority_root),
                    "setup_owner_refused: authority changed before admission"
                );
                detached.retain_for_admission(pointer)?;
                replace = true;
            }
        }
        owner.save(replace)?;
        Ok(owner)
    }

    fn save(&self, replace: bool) -> Result<()> {
        self.require_current_authority()?;
        airk_ipc::private_record::write_private_at(
            &self.authority,
            ACTIVE_FILE,
            &canonical(&self.active),
            MAX_RECOVERY_BYTES,
            replace,
        )?;
        self.authority.sync_all()?;
        Ok(())
    }

    fn require_current_authority(&self) -> Result<()> {
        let named = OpenedDirectory::open(&self.folder)?;
        airk_ipc::endpoint::require_private_directory_handle(named.as_file())?;
        ensure!(
            self.active.authority_root.matches_live(&native(&named)?)
                && named.identity()? == self.authority.identity()?,
            "setup_owner_refused: authority directory name was rebound"
        );
        Ok(())
    }

    fn update(&mut self, next: ActiveSetup) -> Result<()> {
        next.validate_successor(&self.active).map_err(refusal)?;
        let previous = std::mem::replace(&mut self.active, next);
        if let Err(error) = self.save(true) {
            self.active = previous;
            return Err(error);
        }
        Ok(())
    }

    pub fn advance(&mut self, stage: Stage) -> Result<()> {
        if self.active.stage == stage {
            return Ok(());
        }
        let mut next = self.active.clone();
        next.sequence = next
            .sequence
            .checked_add(1)
            .context("setup owner sequence exhausted")?;
        next.stage = stage;
        self.update(next)
    }

    pub fn revalidate(&mut self) -> Result<()> {
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        if let Some(fixture) = airk_ipc::portable_fixture::selected() {
            fixture.require_active(&self.active)?;
        }
        self.require_current_authority()?;
        let mut held = Vec::new();
        // Share identical ancestors between the two snapshots. Each
        // observation still opens the name and compares the fresh identity.
        let mut handles = DirectoryHandles::default();
        let selected =
            snapshot_with_handles(&self.active.operation.locations, &mut held, &mut handles)?;
        if settled_predecessor(&self.active).is_some() {
            let bindings = &self.active.selected_roots;
            let program = bindings.program_replacement.as_ref().map_or_else(
                || binding_root(&bindings.program),
                |replacement| RootObservation::Present {
                    identity: replacement.staged.identity.clone(),
                },
            );
            ensure!(
                program.matches_live(&selected.program),
                "setup_owner_refused: the original program folder changed"
            );
            for (binding, live) in [
                (&bindings.data, &selected.retained.data),
                (&bindings.state, &selected.retained.state),
                (&bindings.cache, &selected.retained.cache),
                (&bindings.logs, &selected.retained.logs),
            ] {
                ensure!(
                    *live == RootObservation::Absent || binding_root(binding).matches_live(live),
                    "setup_owner_refused: an existing predecessor storage folder changed"
                );
            }
            self.held = held;
            return Ok(());
        }
        let settled_removal = self.active.stage == Stage::Settled
            && matches!(self.active.target, Target::Remove { .. });
        for (role, path, binding, observed) in [
            (
                "data",
                &self.active.operation.locations.data,
                &self.active.selected_roots.data,
                &selected.retained.data,
            ),
            (
                "state",
                &self.active.operation.locations.state,
                &self.active.selected_roots.state,
                &selected.retained.state,
            ),
        ] {
            let expected = binding_root(binding);
            if matches!(expected, RootObservation::Present { .. })
                && !(settled_removal && *observed == RootObservation::Absent)
            {
                ensure!(
                    expected.matches_live(observed),
                    "setup_owner_refused: the original {role} folder {path} is missing or changed. Restore the original folder to {path} before retrying"
                );
            }
        }
        let prior = match &self.active.target {
            Target::Place { publication } => publication
                .prior
                .as_ref()
                .map(|image| {
                    snapshot_with_handles(&image.record.locations, &mut held, &mut handles)
                })
                .transpose()?,
            Target::Remove { .. } => None,
        };
        self.active
            .validate_live_roots(&native(&self.authority)?, &selected, prior.as_ref(), None)
            .map_err(refusal)?;
        self.held = held;
        Ok(())
    }

    fn require_unstarted_removal(&self, pointer: &Path) -> Result<()> {
        let Target::Remove { installation } = &self.active.target else {
            bail!("setup_owner_refused: an original removal is required");
        };
        // observe_record already verified the current authority and live roots.
        // Removal never creates replacement roots during admission.
        let record = Path::new(&installation.pointer.program).join(RECORD_FILE);
        ensure!(
            self.active.stage == Stage::Admitted
                && self.active.sequence == 1
                && optional(pointer, MAX_POINTER_BYTES)?.as_deref()
                    == Some(canonical(&installation.pointer).as_slice())
                && optional(&record, MAX_RECORD_BYTES)?.as_deref()
                    == Some(canonical(&installation.record).as_slice()),
            "setup_owner_refused: the original installation or its locations changed"
        );
        Ok(())
    }

    /// This is the sole interrupted-publication exception. Actual inventory,
    /// source image and live-root admission remain mandatory at its caller.
    pub fn existing(&self, pointer: &Path) -> Result<Option<Installed>> {
        self.existing_with_orphan(pointer, None)
    }

    /// Same as [`Self::existing`], additionally permitting an admitted Row 5
    /// placement (no prior, no candidate written yet) to recognize its exact
    /// reviewed leftover `current.json` pointer while `<program>` is still
    /// definitely missing, so a resumed run after `active-setup.json` was
    /// saved and before `current.json` was removed can verify and delete it.
    pub fn existing_with_orphan(
        &self,
        pointer: &Path,
        expected_orphan: Option<&airk_core::install_record::InstallPointer>,
    ) -> Result<Option<Installed>> {
        let pointer_bytes = optional(pointer, MAX_POINTER_BYTES)?;
        let installed = |image: &InstallationImage| Installed {
            pointer: image.pointer.clone(),
            record: image.record.clone(),
        };
        match &self.active.target {
            Target::Place { publication } => {
                let candidate_bytes = optional(
                    &Path::new(&publication.candidate.pointer.program).join(RECORD_FILE),
                    MAX_RECORD_BYTES,
                )?;
                let prior_bytes = publication
                    .prior
                    .as_ref()
                    .filter(|prior| prior.pointer.program != publication.candidate.pointer.program)
                    .map(|prior| {
                        optional(
                            &Path::new(&prior.pointer.program).join(RECORD_FILE),
                            MAX_RECORD_BYTES,
                        )
                    })
                    .transpose()?
                    .flatten();
                match publication.observe(
                    pointer_bytes.as_deref(),
                    candidate_bytes.as_deref(),
                    prior_bytes.as_deref(),
                ) {
                    Ok(PublicationPosition::PairPublished) => {
                        Ok(Some(installed(&publication.candidate)))
                    }
                    Ok(_) if self.active.stage == Stage::Settled => {
                        bail!("setup_owner_refused: settled candidate pair changed")
                    }
                    Ok(_) => Ok(publication.prior.as_ref().map(installed)),
                    Err(airk_core::install_record::Refusal::RecordDigestMismatch)
                        if self.active.stage != Stage::Settled
                            && candidate_bytes.is_none()
                            && prior_bytes.is_none()
                            && publication.prior.as_ref().is_some_and(|prior| {
                                prior.pointer.program == publication.candidate.pointer.program
                                    && pointer_bytes.as_deref()
                                        == Some(canonical(&prior.pointer).as_slice())
                            }) =>
                    {
                        Ok(publication.prior.as_ref().map(installed))
                    }
                    Err(airk_core::install_record::Refusal::RecordDigestMismatch)
                        if self.active.stage == Stage::Admitted
                            && publication.prior.is_none()
                            && candidate_bytes.is_none()
                            && expected_orphan.is_some_and(|orphan| {
                                *orphan != publication.candidate.pointer
                                    && pointer_bytes.as_deref()
                                        == Some(canonical(orphan).as_slice())
                            }) =>
                    {
                        let orphan = expected_orphan.expect("checked above");
                        ensure!(
                            files::probe_installation_path(Path::new(&orphan.program))?
                                == airk_installer::path_absence::PathProbe::DefinitelyMissing,
                            "setup_review_changed: the deleted AIRK program folder at {} reappeared; run Setup again",
                            super::display_path(Path::new(&orphan.program))
                        );
                        Ok(None)
                    }
                    Err(error) => Err(refusal(error)),
                }
            }
            Target::Remove { installation } => {
                let record = optional(
                    &Path::new(&installation.pointer.program).join(RECORD_FILE),
                    MAX_RECORD_BYTES,
                )?;
                ensure!(
                    pointer_bytes
                        .as_deref()
                        .is_none_or(|bytes| bytes == canonical(&installation.pointer))
                        && record
                            .as_deref()
                            .is_none_or(|bytes| bytes == canonical(&installation.record))
                        && !(pointer_bytes.is_some() && record.is_none()),
                    "removal_ownership_unproven: foreign pointer or record"
                );
                if self.active.stage == Stage::Settled {
                    ensure!(
                        pointer_bytes.is_none() && record.is_none(),
                        "removal_ownership_unproven: settled files remain"
                    );
                }
                Ok(Some(installed(installation)))
            }
        }
    }

    /// Whether this update replaces an app in place whose sign-in entry may
    /// still be another one: the versions differ in it, or the setup that
    /// placed the present app did not get to renew it.
    pub fn renews_login(&self) -> bool {
        matches!(&self.active.target, Target::Place { publication }
        if publication.prior.as_ref().is_some_and(|prior| {
            prior.pointer.program == publication.candidate.pointer.program
                && (super::mac_login::entry_changed(
                    &prior.record.version,
                    &publication.candidate.record.version,
                ) || self.prior_left_login(&prior.record))
        }))
    }

    /// Whether the receipt of the setup that placed `prior` shows that it did
    /// not finish and did not register the sign-in entry. No readable receipt
    /// is no proof.
    fn prior_left_login(&self, prior: &InstallRecord) -> bool {
        let id = prior.installed_by.operation_id;
        self.prior_state(prior)
            .and_then(|state| files::read_receipt(&state, &id))
            .ok()
            .flatten()
            .is_some_and(|receipt| {
                receipt.operation_id == id
                    && (!receipt.closed || receipt.failure.is_some())
                    && !receipt.reached(airk_core::install_record::SetupPhase::LoginRegistered)
            })
    }

    /// The state folder of the replaced installation. A settings reset in this
    /// setup has moved it.
    fn prior_state(&self, prior: &InstallRecord) -> Result<PathBuf> {
        Ok(
            super::settings_reset::Pending::load(&self.folder.join("current.json"))?
                .filter(|reset| reset.selected_by(&self.active))
                .map(|reset| reset.previous_state())
                .transpose()?
                .flatten()
                .unwrap_or_else(|| PathBuf::from(&prior.locations.state)),
        )
    }

    pub fn authorize_login(&mut self, install_id: Incarnation, action: &str) -> Result<()> {
        use airk_core::install_record::setup_recovery::active::Stage;
        match &self.active.target {
            Target::Place { publication } => {
                let candidate = self.active.stage == Stage::PairPublished
                    && publication.candidate.record.install_id == install_id
                    && matches!(action, "status" | "register")
                    && (self.active.operation.options.login_startup || self.renews_login());
                let prior = matches!(self.active.stage, Stage::Admitted | Stage::Prepared)
                    && matches!(action, "status" | "unregister")
                    && publication.prior.as_ref().is_some_and(|prior| {
                        prior.record.install_id == install_id
                            && prior.pointer.program != publication.candidate.pointer.program
                    });
                ensure!(
                    candidate || prior,
                    "login_startup_owner_unproven: registration change not authorized"
                );
            }
            Target::Remove { installation } => ensure!(
                (self.active.stage == Stage::Prepared && matches!(action, "status" | "unregister")
                    || self.active.stage == Stage::Admitted && action == "status")
                    && installation.record.install_id == install_id,
                "login_startup_owner_unproven: removal registration not authorized"
            ),
        }
        // The retained authority owns this transaction's pointer. Consulting
        // the process-global installation here could authenticate another
        // installation when this owner was loaded from an isolated location.
        self.existing(&self.folder.join("current.json"))?;
        self.revalidate()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn placement_requested_login(&self, installed: &Installed) -> Result<bool> {
        let id = installed.record.installed_by.operation_id;
        let history = self.authority.open_child(OsStr::new("setup-history"))?;
        airk_ipc::endpoint::require_private_directory_handle(history.as_file())?;
        let bytes = airk_ipc::private_record::read_private_at(
            &history,
            &format!("{id}.json"),
            MAX_RECOVERY_BYTES,
        )?
        .context("original placement history is missing")?;
        let previous: ActiveSetup = serde_json::from_slice(&bytes)?;
        validate_active(&previous)?;
        ensure!(
            canonical(&previous) == bytes
                && previous.stage == Stage::Settled
                && previous.operation.operation_id == id
                && previous
                    .authority_root
                    .matches_live(&self.active.authority_root)
                && matches!(&previous.target, Target::Place { publication }
                    if publication.candidate == image(installed)),
            "original placement history does not match the admitted installation"
        );
        let state = self.prior_state(&installed.record)?;
        let receipt =
            files::read_receipt(&state, &id)?.context("original placement receipt is missing")?;
        previous.validate_settlement(&receipt).map_err(refusal)?;
        Ok(previous.operation.options.login_startup)
    }

    pub fn prior_inventory(
        &self,
        root: &OpenedDirectory,
        expected: airk_core::identity::Sha256Digest,
    ) -> Result<files::PayloadInventory> {
        use std::io::Read;
        let state = self
            .pinned_root("state")?
            .context("selected state root missing")?;
        let setup = private_child(&state, "setup")?;
        let retained = private_child(&setup, "prior-inventories")?;
        let name = format!("{}.json", self.active.operation.operation_id);
        let limit = airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES;
        let bytes = if let Some(bytes) =
            airk_ipc::private_record::read_private_at(&retained, &name, limit)?
        {
            bytes
        } else {
            let from_program = match root.open_file(OsStr::new(
                airk_core::install_record::payload_inventory::INVENTORY_FILE,
            )) {
                Ok(file) => {
                    let mut bytes = Vec::new();
                    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
                    Some(bytes)
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            let bytes = match from_program {
                Some(bytes) => bytes,
                None => {
                    let state =
                        super::settings_reset::Pending::load(&self.folder.join("current.json"))?
                            .filter(|reset| reset.selected_by(&self.active))
                            .map(|reset| reset.previous_state())
                            .transpose()?
                            .flatten()
                            .unwrap_or_else(|| {
                                PathBuf::from(&self.active.operation.locations.state)
                            });
                    find_prior_inventory_bytes_in_dir(
                        &state.join("setup").join("prior-inventories"),
                        expected,
                    )?
                    .context("original payload inventory is missing")?
                }
            };
            files::PayloadInventory::decode(&bytes, expected)?;
            airk_ipc::private_record::write_private_at(&retained, &name, &bytes, limit, false)?;
            bytes
        };
        files::PayloadInventory::decode(&bytes, expected)
    }

    pub fn moved_prior(&self) -> Result<Option<(Installed, OpenedDirectory)>> {
        let Target::Place { publication } = &self.active.target else {
            return Ok(None);
        };
        let Some(prior) = publication
            .prior
            .as_ref()
            .filter(|prior| prior.pointer.program != publication.candidate.pointer.program)
        else {
            return Ok(None);
        };
        let binding = &self
            .active
            .prior_roots
            .as_ref()
            .context("prior roots missing")?
            .program;
        let RootObservation::Present { identity } = binding else {
            bail!("prior program identity missing")
        };
        let root = self
            .held_root(identity, Path::new(&prior.pointer.program))?
            .context("prior program not pinned")?;
        Ok(Some((
            Installed {
                pointer: prior.pointer.clone(),
                record: prior.record.clone(),
            },
            root,
        )))
    }

    pub fn authority(&self) -> &OpenedDirectory {
        &self.authority
    }

    pub fn candidate(&self) -> Result<&InstallationImage> {
        match &self.active.target {
            Target::Place { publication } => Ok(&publication.candidate),
            _ => bail!("setup_owner_refused: removal has no candidate"),
        }
    }

    /// The settled setup `id` of the installation that this admitted removal
    /// owns. Only that setup's own history record counts, so an unrelated
    /// damaged record neither grants nor hides the proof. Its receipt is `None`
    /// only when the file is really absent.
    pub(super) fn settled_placement(
        &self,
        id: Incarnation,
    ) -> Result<(ActiveSetup, Option<SetupReceipt>)> {
        let Target::Remove { installation } = &self.active.target else {
            bail!("setup_owner_refused: program removal is not admitted");
        };
        self.require_current_authority()?;
        let history = self
            .authority
            .open_child(OsStr::new("setup-history"))
            .context("setup owner has not settled")?;
        airk_ipc::endpoint::require_private_directory_handle(history.as_file())?;
        let bytes = airk_ipc::private_record::read_private_at(
            &history,
            &format!("{id}.json"),
            MAX_RECOVERY_BYTES,
        )?
        .context("setup owner has not settled")?;
        let active: ActiveSetup = serde_json::from_slice(&bytes)?;
        validate_active(&active)?;
        ensure!(
            canonical(&active) == bytes
                && active.operation.operation_id == id
                && active
                    .authority_root
                    .matches_live(&native(&self.authority)?),
            "setup_owner_refused: completed history changed"
        );
        ensure!(
            active.stage == Stage::Settled,
            "setup owner has not settled"
        );
        // A settings reset can move the receipt with the earlier state folder.
        // The settled owner was published only after it validated that receipt.
        let state = Path::new(&active.operation.locations.state);
        let receipt = match OpenedDirectory::open(&state.join("setup")) {
            Ok(setup) => airk_ipc::private_record::read_private_at(
                &setup,
                &format!("{id}.json"),
                airk_core::install_record::MAX_SETUP_RECEIPT_BYTES,
            )?
            .map(|bytes| SetupReceipt::decode(&bytes))
            .transpose()
            .map_err(refusal)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if let Some(receipt) = &receipt {
            active.validate_settlement(receipt).map_err(refusal)?;
        }
        let same_installation = matches!(&active.target, Target::Place { publication }
            if publication.candidate.record.install_id == installation.record.install_id);
        ensure!(
            same_installation
                && active.operation.locations == self.active.operation.locations
                && active.selected_roots.program_replacement.is_none()
                && binding_root(&active.selected_roots.program)
                    .matches_live(&binding_root(&self.active.selected_roots.program)),
            "its request does not identify this stage and installation"
        );
        Ok((active, receipt))
    }

    pub fn pinned_root(&self, role: &str) -> Result<Option<OpenedDirectory>> {
        let binding = match role {
            "program" => &self.active.selected_roots.program,
            "data" => &self.active.selected_roots.data,
            "state" => &self.active.selected_roots.state,
            "cache" => &self.active.selected_roots.cache,
            "logs" => &self.active.selected_roots.logs,
            _ => bail!("setup_owner_refused: unknown retained role"),
        };
        let expected = match &binding.initial {
            RootObservation::Present { identity } => Some(identity),
            RootObservation::Absent => binding.created.as_ref().map(|created| &created.identity),
        };
        let Some(expected) = expected else {
            return Ok(None);
        };
        let path = plan::roles(&self.active.operation.locations)
            .into_iter()
            .find_map(|(name, path)| (name == role).then_some(path))
            .context("setup owner role missing")?;
        if !path.try_exists()?
            && matches!(self.active.target, Target::Remove { .. })
            && (self.active.stage == Stage::Settled
                || role == "program" && self.active.stage == Stage::RemovalApplied)
        {
            return Ok(None);
        }
        self.held_root(expected, &path)?
            .map(Some)
            .context("setup_owner_refused: retained root is not pinned")
    }

    fn held_root(&self, expected: &RootIdentity, _path: &Path) -> Result<Option<OpenedDirectory>> {
        #[cfg(windows)]
        for pin in &self.held {
            if &native(pin)? == expected {
                return Ok(Some(pin.clone()));
            }
        }
        #[cfg(unix)]
        {
            // Device numbers may have been reassigned to another mounted
            // filesystem. Compare the named root first, then use its full
            // current identity to select the handle pinned during review.
            let named = OpenedDirectory::open(_path)?;
            airk_ipc::endpoint::require_private_directory_handle(named.as_file())?;
            let identity = named.identity()?;
            if expected.matches_live(&native(&named)?) {
                for pin in &self.held {
                    if pin.identity()? == identity {
                        return Ok(Some(pin.clone()));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Reconcile a terminal receipt whose owner did not reach settlement.
    /// The live publication or removal boundary must agree with the receipt.
    pub(super) fn unsettled_completion_receipt(
        &self,
        pointer: &Path,
    ) -> Result<Option<SetupReceipt>> {
        if !matches!(
            self.active.stage,
            Stage::PairPublished | Stage::RemovalApplied
        ) {
            return Ok(None);
        }
        let receipt = files::read_receipt(
            Path::new(&self.active.operation.locations.state),
            &self.active.operation.operation_id,
        )?;
        let Some(receipt) =
            receipt.filter(|receipt| self.active.validate_completion(receipt).is_ok())
        else {
            return Ok(None);
        };
        match &self.active.target {
            Target::Place { publication } => {
                let actual = self
                    .existing(pointer)?
                    .context("completed placement is missing")?;
                ensure!(
                    actual.record == publication.candidate.record
                        && actual.pointer == publication.candidate.pointer,
                    "setup_owner_refused: completed placement changed"
                );
                if receipt.failure.is_none() {
                    super::verify_existing(pointer)?;
                }
            }
            Target::Remove { installation } => {
                ensure!(
                    optional(pointer, MAX_POINTER_BYTES)?.is_none()
                        && optional(
                            &Path::new(&installation.pointer.program).join(RECORD_FILE),
                            MAX_RECORD_BYTES
                        )?
                        .is_none(),
                    "setup_owner_refused: completed removal still has installation records"
                );
            }
        }
        Ok(Some(receipt))
    }

    /// A settled private removal may outlive its original receipt after purge
    /// or after the user removes both kept data and state.
    pub(super) fn verify_settled_for_setup(&self, pointer: &Path) -> Result<()> {
        if settled_predecessor(&self.active).is_some() || settled_keep_data_absent(&self.active)? {
            self.existing(pointer)?;
            return Ok(());
        }
        let state = Path::new(&self.active.operation.locations.state);
        let receipt = state
            .join("setup")
            .join(format!("{}.json", self.active.operation.operation_id));
        if self.active.stage == Stage::Settled
            && matches!(self.active.target, Target::Remove { .. })
            && plan::purges(self.active.operation.kind, &self.active.operation.options)
            && std::fs::symlink_metadata(&receipt)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            && (!state.try_exists()? || files::setup_receipts_only(state)?)
        {
            self.existing(pointer)?;
            return Ok(());
        }
        self.settled_receipt(pointer)?;
        Ok(())
    }

    pub fn settled_receipt(&self, pointer: &Path) -> Result<SetupReceipt> {
        let state = &self.active.operation.locations.state;
        let receipt = files::read_receipt(Path::new(state), &self.active.operation.operation_id)
            .with_context(|| format!(
                "setup_owner_refused: the settled setup receipt is unreadable or malformed in {state}"
            ))?
            .with_context(|| format!(
                "setup_owner_refused: the settled setup receipt is missing from {state}; restore the original state location before retrying"
            ))?;
        self.active.validate_settlement(&receipt).map_err(refusal)
            .context("setup_owner_refused: the settled setup receipt does not match the original operation or its successful phases")?;
        self.existing(pointer)?;
        Ok(receipt)
    }

    #[cfg(windows)]
    pub(super) fn removal_inventory(&self, retain: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
        use airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES;
        use airk_ipc::private_record;
        let Some(state) = self.pinned_root("state")? else {
            ensure!(retain.is_none(), "retired setup state missing");
            return Ok(None);
        };
        let setup = state.open_child(OsStr::new("setup"))?;
        let retained = if retain.is_some() {
            private_child(&setup, "prior-inventories")?
        } else {
            match setup.open_child(OsStr::new("prior-inventories")) {
                Ok(root) => root,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        };
        let name = format!("{}.json", self.active.operation.operation_id);
        let saved = private_record::read_private_at(&retained, &name, MAX_INVENTORY_BYTES)?;
        if let Some(raw) = retain {
            if let Some(saved) = &saved {
                ensure!(saved == raw, "retired payload inventory custody changed");
            } else {
                private_record::write_private_at(
                    &retained,
                    &name,
                    raw,
                    MAX_INVENTORY_BYTES,
                    false,
                )?;
                retained.sync_all()?;
            }
        }
        Ok(saved)
    }

    pub fn remove_program_root(&mut self, path: &Path) -> Result<()> {
        ensure!(
            matches!(self.active.target, Target::Remove { .. })
                && matches!(self.active.stage, Stage::RemovalApplied | Stage::Settled),
            "setup_owner_refused: program removal is not admitted"
        );
        #[cfg(unix)]
        ensure!(
            plan::purges(self.active.operation.kind, &self.active.operation.options),
            "program_root_preserved: empty Unix directories are retained for Keep"
        );
        let pin = self
            .pinned_root("program")?
            .context("original program root missing")?;
        self.remove_bound_empty_directory(path, pin)
    }

    pub(super) fn remove_empty_purged_root(&mut self, role: &str, path: &Path) -> Result<()> {
        ensure!(
            self.active.stage == Stage::Settled
                && matches!(self.active.target, Target::Remove { .. })
                && plan::purges(self.active.operation.kind, &self.active.operation.options)
                && matches!(role, "data" | "cache" | "logs")
                && plan::roles(&self.active.operation.locations)
                    .iter()
                    .any(|(name, selected)| *name == role && selected == path),
            "setup_owner_refused: empty folder cleanup requires the settled purge"
        );
        if let Some(pin) = self.pinned_root(role)?
            && std::fs::read_dir(path)?.next().transpose()?.is_none()
        {
            self.remove_bound_empty_directory(path, pin)?;
        }
        Ok(())
    }

    fn remove_bound_empty_directory(&mut self, path: &Path, pin: OpenedDirectory) -> Result<()> {
        let expected = pin.identity()?;
        let parent = OpenedDirectory::open(path.parent().context("directory parent missing")?)?;
        #[cfg(windows)]
        {
            let mut retained = Vec::new();
            for held in &self.held {
                if held.identity()? != expected {
                    retained.push(held.clone());
                }
            }
            self.held = retained;
            drop(pin);
        }
        super::effects::program_files::remove_verified_empty_child(
            &parent,
            path.file_name().context("directory name missing")?,
            expected,
        )
    }

    pub fn settle(&mut self, receipt: &SetupReceipt) -> Result<()> {
        let mut next = self.active.clone();
        next.sequence = next
            .sequence
            .checked_add(1)
            .context("setup owner sequence exhausted")?;
        next.stage = Stage::Settled;
        next.validate_settlement(receipt).map_err(refusal)?;
        self.revalidate()?;
        let pointer = self.folder.join("current.json");
        match &self.active.target {
            Target::Place { publication } => {
                let actual = self
                    .existing(&pointer)?
                    .context("settlement candidate missing")?;
                ensure!(
                    actual.pointer == publication.candidate.pointer
                        && actual.record == publication.candidate.record,
                    "setup_owner_refused: settlement pair changed"
                );
            }
            Target::Remove { installation } => {
                ensure!(
                    optional(&pointer, MAX_POINTER_BYTES)?.is_none()
                        && optional(
                            &Path::new(&installation.pointer.program).join(RECORD_FILE),
                            MAX_RECORD_BYTES
                        )?
                        .is_none(),
                    "setup_owner_refused: removal files remain"
                );
            }
        }
        self.update(next)
    }

    pub fn reopen_failed(&mut self, receipt: &mut SetupReceipt) -> Result<()> {
        ensure!(
            receipt.closed
                && receipt.failure.is_some()
                && receipt.operation_sha256 == self.active.operation_sha256
                && receipt.operation_id == self.active.operation.operation_id,
            "setup_owner_refused: failure belongs to another operation"
        );
        self.revalidate()?;
        let bytes = canonical(receipt);
        let folder = Path::new(&self.active.operation.locations.state)
            .join("setup")
            .join("failures");
        let state = self
            .pinned_root("state")?
            .context("setup state root missing")?;
        let setup = private_child(&state, "setup")?;
        let pin = private_child(&setup, "failures")?;
        airk_ipc::endpoint::require_private_directory_handle(pin.as_file())?;
        let name = format!(
            "{}-{}.json",
            receipt.operation_id,
            files::digest_bytes(&bytes)
        );
        if let Some(previous) = optional(&folder.join(&name), MAX_RECOVERY_BYTES)? {
            ensure!(
                previous == bytes,
                "setup_owner_refused: failure archive changed"
            );
        } else {
            airk_ipc::private_record::write_private_at(
                &pin,
                &name,
                &bytes,
                MAX_RECOVERY_BYTES,
                false,
            )?;
            pin.sync_all()?;
        }
        if receipt
            .steps
            .last()
            .is_some_and(|step| step.phase == airk_core::install_record::SetupPhase::Complete)
        {
            receipt.steps.pop();
        }
        ensure!(
            !receipt
                .steps
                .iter()
                .any(|step| step.phase == airk_core::install_record::SetupPhase::Complete),
            "setup_owner_refused: invalid terminal failure history"
        );
        receipt
            .steps
            .retain(|step| step.phase != airk_core::install_record::SetupPhase::LoginFailed);
        receipt.closed = false;
        receipt.failure = None;
        files::write_receipt(&state, receipt)
    }

    pub fn ensure_roots(&mut self) -> Result<()> {
        if self.active.stage != Stage::Admitted {
            return self.revalidate();
        }
        let locations = self.active.operation.locations.clone();
        for (role, path) in plan::roles(&locations) {
            if plan::removes(self.active.operation.kind) {
                break;
            }
            let binding = match role {
                "program" => &self.active.selected_roots.program,
                "data" => &self.active.selected_roots.data,
                "state" => &self.active.selected_roots.state,
                "cache" => &self.active.selected_roots.cache,
                "logs" => &self.active.selected_roots.logs,
                _ => unreachable!(),
            };
            if matches!(binding.initial, RootObservation::Present { .. }) {
                continue;
            }
            if path.try_exists()? {
                ensure!(
                    binding.created.is_some(),
                    "setup_owner_refused: an unbound root appeared"
                );
                continue;
            }
            let parent_path = path.parent().context("root parent missing")?;
            prepare_parents(parent_path)?;
            let parent = OpenedDirectory::open(parent_path)?;
            airk_ipc::endpoint::require_protected_parent_handle(parent.as_file())?;
            let created = if let Some(created) = &binding.created {
                created.clone()
            } else {
                use ring::rand::SecureRandom;
                let mut bytes = [0; 16];
                ring::rand::SystemRandom::new()
                    .fill(&mut bytes)
                    .map_err(|_| anyhow::anyhow!("root staging nonce unavailable"))?;
                let nonce = Incarnation::from_bytes(bytes);
                let staged =
                    parent_path.join(staging(self.active.operation.operation_id, role, nonce));
                let pin = airk_ipc::endpoint::create_root_at(
                    &parent,
                    staged.file_name().context("staging name")?,
                )?;
                airk_ipc::endpoint::require_private_directory_handle(pin.as_file())?;
                let created = CreatedRoot {
                    identity: native(&pin)?,
                    parent: native(&parent)?,
                    nonce,
                };
                let mut next = self.active.clone();
                next.sequence = next
                    .sequence
                    .checked_add(1)
                    .context("setup owner sequence exhausted")?;
                let selected = match role {
                    "program" => &mut next.selected_roots.program,
                    "data" => &mut next.selected_roots.data,
                    "state" => &mut next.selected_roots.state,
                    "cache" => &mut next.selected_roots.cache,
                    "logs" => &mut next.selected_roots.logs,
                    _ => unreachable!(),
                };
                selected.created = Some(created.clone());
                self.update(next)?;
                created
            };
            ensure!(
                native(&parent)? == created.parent,
                "setup_owner_refused: staging parent changed"
            );
            let name = staging(self.active.operation.operation_id, role, created.nonce);
            {
                let staged = parent.open_child(OsStr::new(&name))?;
                ensure!(
                    native(&staged)? == created.identity,
                    "setup_owner_refused: staging root changed"
                );
            }
            airk_host::install_layout::publish_new_at(
                parent.as_file(),
                parent_path,
                OsStr::new(&name),
                path.file_name().context("root has no name")?,
            )?;
            parent.sync_all()?;
            #[cfg(all(test, windows))]
            super::in_place_journey::interrupt_after(role)?;
        }
        self.revalidate()
    }
}

fn staging(operation: Incarnation, role: &str, nonce: Incarnation) -> String {
    format!(".airk-setup-{operation}-{role}-{nonce}")
}

fn binding_root(binding: &RootBinding) -> RootObservation {
    binding.created.as_ref().map_or_else(
        || binding.initial.clone(),
        |root| RootObservation::Present {
            identity: root.identity.clone(),
        },
    )
}

fn settled_predecessor(active: &ActiveSetup) -> Option<&InstallationImage> {
    if active.stage == Stage::Settled
        && let Target::Place { publication } = &active.target
        && in_place::replaces_storage(&publication.candidate.record)
    {
        return Some(&publication.candidate);
    }
    None
}

/// Replacement of another generation uses its settled installation custody without opening
/// anything in the retired state root. The original inventory hash was sealed
/// in the same private operation as the verified published pair.
pub(super) fn replacement_inventory(
    pointer: &Path,
    prior: &InstallationImage,
) -> Result<Option<airk_core::identity::Sha256Digest>> {
    if !in_place::replaces_storage(&prior.record) {
        if let Some(reset) = super::settings_reset::Pending::load(pointer)?
            && let Some(digest) = reset.prior_inventory(prior)
        {
            reset.require_admitted(read_active(pointer)?.as_ref().map(|(active, _)| active))?;
            return Ok(Some(digest));
        }
        return airk_ipc::install_reader::setup_inventory(pointer, prior);
    }
    let authority = OpenedDirectory::open(
        pointer
            .parent()
            .context("install authority parent missing")?,
    )?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let name = format!("{}.json", prior.record.installed_by.operation_id);
    let (active, bytes) = if let Some((active, bytes)) =
        read_active(pointer)?.filter(|(active, _)| {
            active.operation.operation_id == prior.record.installed_by.operation_id
        }) {
        (active, bytes)
    } else {
        let history = authority.open_child(OsStr::new("setup-history"))?;
        airk_ipc::endpoint::require_private_directory_handle(history.as_file())?;
        let Some(bytes) =
            airk_ipc::private_record::read_private_at(&history, &name, MAX_RECOVERY_BYTES)?
        else {
            return Ok(None);
        };
        (serde_json::from_slice(&bytes)?, bytes)
    };
    validate_active(&active)?;
    ensure!(
        canonical(&active) == bytes
            && active.authority_root.matches_live(&native(&authority)?)
            && settled_predecessor(&active) == Some(prior),
        "in_place_payload_unverified: the settled predecessor custody does not match its record"
    );
    Ok(Some(active.operation.payload_inventory_sha256))
}

pub(super) fn approved_inventory(
    pointer: &Path,
    installed: &Installed,
) -> Result<Option<airk_core::identity::Sha256Digest>> {
    airk_ipc::install_reader::setup_inventory(pointer, &image(installed))
}

/// Outcome of reading the current install pointer for placement (Plan / Prepare).
pub(super) enum PlacementRead {
    None,
    Installed(Box<Installed>),
    /// `current.json` exists, `<program>` is proved gone on a connected readable
    /// parent, and neither `active-setup.json` nor `setup-history` has a settled
    /// record for it (Row 5).
    Orphaned(airk_core::install_record::InstallPointer),
    /// `current.json` was already removed by an admitted Row 5 `KeepStorage`
    /// setup whose `active-setup.json` still names the kept `data` and `state`
    /// locations, so even a new operation planning after a stop right after
    /// pointer removal keeps those folders in view.
    UnsettledKeepStorage(Box<Locations>),
}

pub(super) fn read_installation_for_placement() -> Result<Option<Installed>> {
    match read_placement_installation()? {
        PlacementRead::Installed(installed) => Ok(Some(*installed)),
        PlacementRead::None
        | PlacementRead::Orphaned(_)
        | PlacementRead::UnsettledKeepStorage(_) => Ok(None),
    }
}

pub(super) fn read_placement_installation() -> Result<PlacementRead> {
    read_placement_at_pointer(&files::pointer_path()?)
}

pub(super) fn read_placement_at_pointer(path: &Path) -> Result<PlacementRead> {
    use airk_installer::path_absence::PathProbe;

    let Some(pointer) = files::read_pointer_at(path)? else {
        if let Ok(Some((active, _))) = read_active(path)
            && active.stage != Stage::Settled
            && matches!(&active.target, Target::Place { publication } if publication.prior.is_none())
            && matches!(
                active.selected_roots.state.initial,
                RootObservation::Present { .. }
            )
        {
            return Ok(PlacementRead::UnsettledKeepStorage(Box::new(
                active.operation.locations,
            )));
        }
        return Ok(PlacementRead::None);
    };
    let program = PathBuf::from(&pointer.program);
    let program_probe = files::probe_installation_path(&program)?;
    let record_probe = if program_probe == PathProbe::Present {
        files::probe_installation_path(&program.join(&pointer.record))?
    } else {
        PathProbe::DefinitelyMissing
    };
    if program_probe == PathProbe::Present && record_probe == PathProbe::Present {
        let record = files::read_record_for_pointer(&pointer, true)?;
        return Ok(PlacementRead::Installed(Box::new(Installed {
            pointer,
            record,
        })));
    }
    if let Some(installed) = settled_installation_for_pointer(path, &pointer)? {
        return Ok(PlacementRead::Installed(Box::new(installed)));
    }
    if let Some((active, _)) = read_active(path)?
        && active.stage != Stage::Settled
    {
        let owned_by_active = match &active.target {
            Target::Place { publication } => {
                publication.candidate.pointer == pointer
                    || publication
                        .prior
                        .as_ref()
                        .is_some_and(|prior| prior.pointer == pointer)
            }
            Target::Remove { installation } => installation.pointer == pointer,
        };
        if owned_by_active {
            return Ok(PlacementRead::None);
        }
    }
    if program_probe == PathProbe::Present {
        bail!(
            "in_place_payload_unverified: cannot verify the surviving files in {} because both the install record and setup history are missing. Rename {} to another name and run Setup again",
            super::display_path(&program),
            super::display_path(&program)
        );
    }
    Ok(PlacementRead::Orphaned(pointer))
}

/// Read-only lookup of a settled placement's recorded `program` folder
/// identity, so `plan_report` and `Prepare` can detect when the user deleted
/// and recreated `<program>` as a new directory.
pub(super) fn settled_program_identity(
    pointer: &Path,
    expected: &airk_core::install_record::InstallPointer,
) -> Result<Option<RootIdentity>> {
    let folder = pointer.parent().context("install pointer parent")?;
    let authority = OpenedDirectory::open(folder)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let live_authority = native(&authority)?;
    let extract = |active: ActiveSetup| -> Option<RootIdentity> {
        if active.stage != Stage::Settled
            || !active.authority_root.matches_live(&live_authority)
            || active.validate().is_err()
        {
            return None;
        }
        let Target::Place { publication } = &active.target else {
            return None;
        };
        if publication.candidate.pointer != *expected {
            return None;
        }
        if let Some(replacement) = &active.selected_roots.program_replacement {
            return Some(replacement.staged.identity.clone());
        }
        match binding_root(&active.selected_roots.program) {
            RootObservation::Present { identity } => Some(identity),
            RootObservation::Absent => None,
        }
    };
    if let Ok(Some((active, _))) = read_active(pointer)
        && let Some(identity) = extract(active)
    {
        return Ok(Some(identity));
    }
    let history_dir = folder.join("setup-history");
    let history = match authority.open_child(OsStr::new("setup-history")) {
        Ok(dir) => dir,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    airk_ipc::endpoint::require_private_directory_handle(history.as_file())?;
    let mut entries: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&history_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && let Some(name) = entry.file_name().to_str()
            && name.ends_with(".json")
        {
            entries.push(name.to_owned());
        }
    }
    entries.sort();
    for name in entries {
        let Some(raw) =
            airk_ipc::private_record::read_private_at(&history, &name, MAX_RECOVERY_BYTES)?
        else {
            continue;
        };
        let Ok(preview) = serde_json::from_slice::<ActiveSetup>(&raw) else {
            continue;
        };
        let Ok(active) = ActiveSetup::decode(&raw, &preview.operation) else {
            continue;
        };
        if let Some(identity) = extract(active) {
            return Ok(Some(identity));
        }
    }
    Ok(None)
}

/// Read-only lookup of a settled placement matching `expected` pointer across
/// `active-setup.json` and `setup-history/*.json`, without requiring `<program>`
/// or `<data>` to still exist on disk.
pub(super) fn settled_installation_for_pointer(
    pointer: &Path,
    expected: &airk_core::install_record::InstallPointer,
) -> Result<Option<Installed>> {
    let folder = pointer.parent().context("install pointer parent")?;
    let authority = OpenedDirectory::open(folder)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    let live_authority = native(&authority)?;
    let matches_settled = |active: ActiveSetup| -> Option<Installed> {
        if active.stage != Stage::Settled
            || !active.authority_root.matches_live(&live_authority)
            || active.validate().is_err()
        {
            return None;
        }
        let Target::Place { publication } = active.target else {
            return None;
        };
        if publication.candidate.pointer == *expected && publication.candidate.validate().is_ok() {
            Some(Installed {
                pointer: publication.candidate.pointer,
                record: publication.candidate.record,
            })
        } else {
            None
        }
    };
    if let Some((active, _)) = read_active(pointer)?
        && let Some(found) = matches_settled(active)
    {
        return Ok(Some(found));
    }
    let history_dir = folder.join("setup-history");
    let history = match authority.open_child(OsStr::new("setup-history")) {
        Ok(dir) => dir,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    airk_ipc::endpoint::require_private_directory_handle(history.as_file())?;
    let mut entries: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&history_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && let Some(name) = entry.file_name().to_str()
            && name.ends_with(".json")
        {
            entries.push(name.to_owned());
        }
    }
    entries.sort();
    for name in entries {
        let Some(raw) =
            airk_ipc::private_record::read_private_at(&history, &name, MAX_RECOVERY_BYTES)?
        else {
            continue;
        };
        let Ok(preview) = serde_json::from_slice::<ActiveSetup>(&raw) else {
            continue;
        };
        let Ok(active) = ActiveSetup::decode(&raw, &preview.operation) else {
            continue;
        };
        if let Some(found) = matches_settled(active) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

#[cfg(windows)]
pub(super) fn has_settled_placement(pointer: &Path, image: &InstallationImage) -> Result<bool> {
    Ok(settled_installation_for_pointer(pointer, &image.pointer)?
        .is_some_and(|found| found.record == image.record))
}

/// Read-only search in `<state>/setup/prior-inventories` for a saved inventory
/// whose SHA-256 equals `expected`.
pub(super) fn find_prior_inventory_in_state(
    state: &Path,
    expected: airk_core::identity::Sha256Digest,
) -> Result<Option<files::PayloadInventory>> {
    let dir = state.join("setup").join("prior-inventories");
    let Some(bytes) = find_prior_inventory_bytes_in_dir(&dir, expected)? else {
        return Ok(None);
    };
    Ok(Some(files::PayloadInventory::decode(&bytes, expected)?))
}

fn find_prior_inventory_bytes_in_dir(
    dir: &Path,
    expected: airk_core::identity::Sha256Digest,
) -> Result<Option<Vec<u8>>> {
    let opened = match OpenedDirectory::open(dir) {
        Ok(dir) => dir,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    airk_ipc::endpoint::require_private_directory_handle(opened.as_file())?;
    let limit = airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && let Some(name) = entry.file_name().to_str()
            && name.ends_with(".json")
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    for name in names {
        let Some(bytes) = airk_ipc::private_record::read_private_at(&opened, &name, limit)? else {
            continue;
        };
        if files::digest_bytes(&bytes) == expected
            && files::PayloadInventory::decode(&bytes, expected).is_ok()
        {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

fn private_child(parent: &OpenedDirectory, name: &str) -> Result<OpenedDirectory> {
    let child = match parent.open_child(OsStr::new(name)) {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            airk_ipc::endpoint::create_root_at(parent, OsStr::new(name))?
        }
        Err(error) => return Err(error.into()),
    };
    airk_ipc::endpoint::require_private_directory_handle(child.as_file())?;
    Ok(child)
}

fn create_private(path: &Path) -> Result<()> {
    let parent = OpenedDirectory::open(path.parent().context("private root parent missing")?)?;
    airk_ipc::endpoint::create_root_at(
        &parent,
        path.file_name().context("private root name missing")?,
    )?;
    Ok(())
}

fn prepare_parents(path: &Path) -> Result<()> {
    if path.try_exists()? {
        files::safe_parent(path)?;
        return Ok(());
    }
    prepare_parents(path.parent().context("root parent missing")?)?;
    create_private(path)
}

#[cfg(test)]
pub(super) mod tests;

/// Verify the settled placement's required storage roots before a new setup
/// proceeds. An older-generation settled predecessor allows its retired storage
/// folders to be absent (matching `Owner::revalidate`), while refusing any
/// existing storage folder whose identity changed. For a same-generation
/// installation, a deleted `<data>` folder (Row 8) is allowed so Setup can
/// recreate it and rebuild missing indexes; a replaced `<data>` folder (present
/// with a different native object identity) or a missing/replaced `<state>`
/// folder still refuses with "Restore the original folder".
pub(super) fn verify_settled_placement_roots(active: &ActiveSetup) -> Result<()> {
    if settled_predecessor(active).is_some() {
        let bindings = &active.selected_roots;
        for (path, binding) in [
            (&active.operation.locations.data, &bindings.data),
            (&active.operation.locations.state, &bindings.state),
            (&active.operation.locations.cache, &bindings.cache),
            (&active.operation.locations.logs, &bindings.logs),
        ] {
            let observed = root(Path::new(path), &mut Vec::new())?;
            ensure!(
                observed == RootObservation::Absent
                    || binding_root(binding).matches_live(&observed),
                "setup_owner_refused: an existing predecessor storage folder changed"
            );
        }
        return Ok(());
    }
    for (role, path, binding, allow_absent) in [
        (
            "data",
            &active.operation.locations.data,
            &active.selected_roots.data,
            true,
        ),
        (
            "state",
            &active.operation.locations.state,
            &active.selected_roots.state,
            false,
        ),
    ] {
        let expected = binding_root(binding);
        if matches!(expected, RootObservation::Present { .. }) {
            let observed = root(Path::new(path), &mut Vec::new())?;
            if !(allow_absent && observed == RootObservation::Absent) {
                ensure!(
                    expected.matches_live(&observed),
                    "setup_owner_refused: the original {role} folder {path} is missing or changed. Restore the original folder to {path} before retrying"
                );
            }
        }
    }
    Ok(())
}

pub(super) fn expendable_folder_notices(
    pointer: &Path,
    recreate: bool,
) -> Result<Vec<super::Leftover>> {
    let Some((active, _)) = read_active(pointer)? else {
        return Ok(Vec::new());
    };
    if active.stage != Stage::Settled || !matches!(active.target, Target::Place { .. }) {
        return Ok(Vec::new());
    }
    let folder = pointer.parent().context("install pointer parent")?;
    let authority = OpenedDirectory::open(folder)?;
    airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
    ensure!(
        active.authority_root.matches_live(&native(&authority)?),
        "setup_owner_refused: authority directory name was rebound"
    );
    verify_settled_placement_roots(&active)?;
    let mut notices = Vec::new();
    for (role, path, binding) in [
        (
            "cache",
            Path::new(&active.operation.locations.cache),
            &active.selected_roots.cache,
        ),
        (
            "logs",
            Path::new(&active.operation.locations.logs),
            &active.selected_roots.logs,
        ),
    ] {
        let observed = root(path, &mut Vec::new())?;
        let original = match &binding.initial {
            RootObservation::Absent => binding.created.as_ref().map(|root| &root.identity),
            RootObservation::Present { identity } => Some(identity),
        };
        if let RootObservation::Present { identity } = &observed
            && original.is_some_and(|original| original.matches_live(identity))
        {
            continue;
        }
        let absent = observed == RootObservation::Absent;
        if recreate && absent {
            prepare_parents(path.parent().context("expendable root parent missing")?)?;
            create_private(path)?;
        }
        let reason = match (recreate, absent) {
            (true, true) => format!("AIRK recreated the missing {role} folder"),
            (false, true) => format!("setup will recreate the missing {role} folder"),
            (_, false) => format!("AIRK is using the new private {role} folder"),
        };
        notices.push(super::Leftover {
            item: path.display().to_string(),
            reason,
            restarts_old_service: false,
        });
    }
    Ok(notices)
}

pub(super) fn ordinary_management_allowed(pointer: &Path) -> Result<()> {
    let Some(owner) = Owner::observe(pointer)? else {
        return Ok(());
    };
    if owner.active.stage == Stage::Settled {
        owner.settled_receipt(pointer)?;
        return Ok(());
    }
    if owner.active.stage == Stage::PairPublished
        && owner.unsettled_completion_receipt(pointer)?.is_some()
    {
        return Ok(());
    }
    Err(owner.unfinished_refusal())
}

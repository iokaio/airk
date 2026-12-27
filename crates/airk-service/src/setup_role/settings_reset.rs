// SPDX-License-Identifier: Apache-2.0
//! Durable custody for the two same-parent moves before a settings reset is admitted.
use super::*;
use airk_core::install_record::setup_recovery::RootIdentity;
use airk_ipc::private_record::{read_private_at, remove_private_at, write_private_at};
use airk_process::directory::OpenedDirectory;
use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, fs, io::ErrorKind};

#[cfg(test)]
mod tests;

const RECORD: &str = "settings-reset.json";
const SCHEMA: &str = "airk-settings-reset/1";
const HISTORY: &str = "settings-reset-history";
const LIMIT: usize = 16 * 1024;
const REVIEW: &str = "settings-reset-review.json";
const LEGACY_LEFT_REASON: &str = "Setup started with new settings and kept this earlier folder. It uses disk space until you delete it.";
const LEFT_SETTINGS: &str = "Setup kept the earlier settings folder under this new name.";
const LEFT_INDEXES: &str = "Setup kept the earlier indexes folder under this new name.";
pub(super) const LEFT_REMOVAL: &str =
    "Kept outside the installed folders. Setup does not delete this earlier folder.";
pub(super) const NEXT_STEPS: &str = "After Setup, add your folders again in AIRK Management.";
const EARLIER_FOLDER_SPACE: &str = "The earlier folder uses disk space until you delete it.";
pub(super) const EARLIER_FOLDERS_SPACE: &str =
    "The earlier folders use disk space until you delete them.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ResetReview {
    pub state: Option<Move>,
    pub data: Option<Move>,
    pub damaged: bool,
    finding: String,
}

impl ResetReview {
    pub(super) fn digest(
        &self,
        locations: &airk_core::install_record::Locations,
        kind: airk_core::install_record::OperationKind,
        prior: Option<Sha256Digest>,
    ) -> Sha256Digest {
        files::digest_bytes(&canonical(&(locations, kind, prior, self)))
    }

    pub(super) fn text(&self) -> String {
        let finding = if self.damaged { "damaged" } else { "missing" };
        let mut text = format!(
            "The AIRK settings database is {finding}. Setup will start with new settings.\r\n"
        );
        let folders: Vec<_> = [("Settings", &self.state), ("Indexes", &self.data)]
            .into_iter()
            .filter_map(|(label, path)| {
                path.as_ref()
                    .map(|path| (label, display_path(path.destination())))
            })
            .collect();
        text.push_str(&folder_summary(&folders, "keeps", "\r\n"));
        text
    }
}

/// A live healthy registry keeps the ordinary read path. The stricter
/// stopped-owner observation is used when settings appear absent or invalid.
pub(super) fn review(
    host: Host,
    operation: &SetupOperation,
    installed: Option<&Installed>,
) -> Result<Option<ResetReview>> {
    let Some(installed) = installed else {
        return Ok(None);
    };
    if !in_place::same_package(host, operation, &installed.record)
        || !in_place::current_state(&installed.record)
        || plan::removes(operation.kind)
    {
        return Ok(None);
    }
    let mut bound = operation.clone();
    bound.locations.clone_from(&installed.record.locations);
    observe_review(&bound)
}

fn observe_review(operation: &SetupOperation) -> Result<Option<ResetReview>> {
    use airk_installer::path_absence::PathProbe;
    use airk_store::service::registry::{ServiceRegistry, SettingsDiagnosis};

    let state = Path::new(&operation.locations.state);
    let data = Path::new(&operation.locations.data);
    let on_disk = files::probe_installation_path(state)? == PathProbe::Present;
    let diagnosis = if on_disk {
        files::owned_folder(state)?;
        ServiceRegistry::diagnose_existing_settings(state)
    } else {
        SettingsDiagnosis::Missing {
            has_leftover_state_files: false,
        }
    };
    let (damaged, leftover, finding) = match diagnosis {
        SettingsDiagnosis::Healthy => return Ok(None),
        SettingsDiagnosis::Missing {
            has_leftover_state_files,
        } => (false, has_leftover_state_files, "missing".into()),
        SettingsDiagnosis::Damaged { detail } => (true, true, detail),
        SettingsDiagnosis::LockedOrUnreadable { detail } => {
            let database = state.join("service-1.4.sqlite3");
            if database.is_file() {
                match in_place::verify_state(state, Some(data), true) {
                    // An otherwise usable live registry needs no settings reset.
                    Ok(_) => return Ok(None),
                    Err(error) if error.is::<in_place::SetupStateBusy>() => return Err(error),
                    Err(_) => {}
                }
            }
            bail!(
                "state_database_unreadable: Setup could not read the AIRK settings database at {}. Close programs using it, check the drive and its permissions, then run Setup again. Nothing was changed. Details: {detail}",
                display_path(&database)
            );
        }
        SettingsDiagnosis::UnsupportedFormat { detail } => bail!(
            "state_database_unsupported: This installer cannot read the AIRK settings at {}. Use an installer that supports these settings. Nothing was changed. Details: {detail}",
            display_path(state)
        ),
    };
    let old_data = match files::probe_installation_path(data)? {
        PathProbe::DefinitelyMissing => false,
        _ => {
            files::owned_folder(data)?;
            airk_store::service::data_scope::has_settings_reset_data(data, state)?
        }
    };
    if !leftover && !old_data && on_disk {
        return Ok(None);
    }
    // The same installed folders produce the same backup names on a second
    // review. Recreated directories give their later reset a new name.
    let suffix = |path: &Path| -> Result<String> {
        let root = OpenedDirectory::open(path)?;
        let id = transaction::native(&root)?;
        let name = files::digest_bytes(&canonical(&id)).to_string();
        Ok(format!(".previous-{}", &name[..12]))
    };
    let state_move = (on_disk && (leftover || old_data))
        .then(|| Move::observe(state, &suffix(state)?))
        .transpose()?;
    let data_move = old_data
        .then(|| Move::observe(data, &suffix(data)?))
        .transpose()?;
    if let Some(data) = &data_move {
        let parent = files::existing_ancestor(state).context("settings parent missing")?;
        let state_volume = transaction::native(&OpenedDirectory::open(&parent)?)?;
        ensure!(
            data.same_volume_as(&state_volume),
            "state_reset_other_drive: Your earlier indexes are on another drive at {}. Keep both folders and contact AIRK support before starting with new settings.",
            display_path(&data.path)
        );
    }
    Ok(Some(ResetReview {
        state: state_move,
        data: data_move,
        damaged,
        finding,
    }))
}

pub(super) fn save_review(folder: &Path, review: Option<&ResetReview>) -> Result<()> {
    in_place::write_scalar(
        folder,
        "plan-needs-state-reset-confirmation.txt",
        if review.is_some_and(|review| review.damaged) {
            "true"
        } else {
            "false"
        },
    )?;
    files::write_owner_file(folder, REVIEW, &canonical(&review))
}

pub(super) fn require_review(
    folder: &Path,
    review: Option<&ResetReview>,
    request: &SetupRequest,
) -> Result<()> {
    let prior = transaction::optional(&folder.join(REVIEW), LIMIT)?;
    if prior.is_some() || request.confirm_settings_reset || review.is_some() {
        ensure!(
            prior.as_deref() == Some(canonical(&review).as_slice()),
            "setup_review_changed: settings_offer_changed: The AIRK settings changed after review. Review them again before continuing."
        );
    }
    ensure!(
        !request.confirm_settings_reset || review.is_some_and(|review| review.damaged),
        "setup_action_changed: settings_offer_changed: Setup no longer offers starting with new settings for a damaged database. Review it again."
    );
    ensure!(
        !review.is_some_and(|review| review.damaged) || request.confirm_settings_reset,
        "state_database_damaged: The AIRK settings database is damaged. Open Setup and approve starting with new settings. Nothing was changed."
    );
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Move {
    path: PathBuf,
    destination: PathBuf,
    parent: RootIdentity,
    original: RootIdentity,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StagedMove {
    reviewed: Move,
    fresh: RootIdentity,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: String,
    install_id: Incarnation,
    prior_digest: Sha256Digest,
    prior_inventory: Sha256Digest,
    operation_id: Incarnation,
    operation_digest: Sha256Digest,
    state: Option<StagedMove>,
    data: Option<StagedMove>,
}

pub(super) struct Pending {
    authority: OpenedDirectory,
    path: PathBuf,
    bytes: Vec<u8>,
    record: Record,
}

/// Durable receipt ownership is compared against the active operation before a
/// caller decides whether to roll back or let the admitted Setup finish.
impl Pending {
    pub(super) fn load(pointer: &Path) -> Result<Option<Self>> {
        let parent = pointer
            .parent()
            .context("installation authority parent missing")?;
        let path = parent.join(RECORD);
        let result = (|| {
            let authority = match fs::symlink_metadata(parent) {
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
                Ok(_) => OpenedDirectory::open(parent)?,
            };
            airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
            let Some(bytes) = read_private_at(&authority, RECORD, LIMIT)? else {
                return Ok(None);
            };
            let record: Record = serde_json::from_slice(&bytes)?;
            ensure!(
                record.schema == SCHEMA && canonical(&record) == bytes,
                "unknown recovery format"
            );
            ensure!(
                record.state.is_some() || record.data.is_some(),
                "empty recovery record"
            );
            Ok(Some(Self {
                authority,
                path: path.clone(),
                bytes,
                record,
            }))
        })();
        result.with_context(|| format!(
            "settings_reset_record_unreadable: Setup could not verify {}. Leave the folders in place and contact AIRK support",
            display_path(&path)
        ))
    }

    pub(super) fn selected_by(
        &self,
        active: &airk_core::install_record::setup_recovery::active::ActiveSetup,
    ) -> bool {
        self.owns(&active.operation)
            && active.operation_sha256 == self.record.operation_digest
            && matches!(
                &active.target,
                airk_core::install_record::setup_recovery::active::Target::Place { publication }
                    if publication.prior.as_ref().is_some_and(|prior|
                        prior.pointer.install_id == self.record.install_id
                            && prior.pointer.record_sha256 == self.record.prior_digest)
            )
    }

    pub(super) fn prior_inventory(
        &self,
        prior: &airk_core::install_record::setup_recovery::InstallationImage,
    ) -> Option<Sha256Digest> {
        (prior.pointer.install_id == self.record.install_id
            && prior.pointer.record_sha256 == self.record.prior_digest)
            .then_some(self.record.prior_inventory)
    }

    pub(super) fn previous_state(&self) -> Result<Option<PathBuf>> {
        let Some(state) = self.record.state.as_ref() else {
            return Ok(None);
        };
        let parent = state.reviewed.open_parent()?;
        let (_, saved) = state.reviewed.names()?;
        let folder = observe(&parent, saved)?.context("the saved settings folder is missing")?;
        ensure!(
            transaction::native(&folder)? == state.reviewed.original,
            "the saved settings folder was replaced"
        );
        Ok(Some(state.reviewed.destination.clone()))
    }

    fn owns(&self, operation: &SetupOperation) -> bool {
        self.record.operation_id == operation.operation_id
            && self.record.operation_digest == files::digest_bytes(&canonical(operation))
    }

    pub(super) fn verify_prior(&self, installed: &Installed) -> Result<()> {
        ensure!(
            self.record.install_id == installed.pointer.install_id
                && self.record.prior_digest == installed.pointer.record_sha256
                && self.record.state.as_ref().is_none_or(
                    |entry| entry.reviewed.path == Path::new(&installed.record.locations.state)
                )
                && self.record.data.as_ref().is_none_or(
                    |entry| entry.reviewed.path == Path::new(&installed.record.locations.data)
                ),
            "settings_reset_record_unreadable: {} belongs to a different installation. Leave the folders in place and contact AIRK support",
            display_path(&self.path)
        );
        Ok(())
    }

    pub(super) fn write(
        pointer: &Path,
        operation: &SetupOperation,
        prior: &Installed,
        review: &ResetReview,
    ) -> Result<Option<Self>> {
        if review.state.is_none() && review.data.is_none() {
            return Ok(None);
        }
        let parent = pointer
            .parent()
            .context("installation authority parent missing")?;
        let authority = OpenedDirectory::open(parent)?;
        airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
        for entry in review.state.iter().chain(&review.data) {
            let available = airk_store::capacity::probe(&entry.path)?.available_to_caller_bytes;
            #[cfg(all(test, windows))]
            let available = in_place_journey::settings_capacity().unwrap_or(available);
            ensure!(
                available >= airk_store::capacity::SAFETY_HEADROOM_BYTES,
                "There is not enough free space for fresh settings at {}. Free up space and run Setup again.",
                entry.path.display()
            );
            let parent = entry.open_parent()?;
            entry.require_ready(&parent)?;
            #[cfg(windows)]
            entry.require_renameable()?;
        }
        let previous = airk_core::install_record::setup_recovery::InstallationImage {
            pointer: prior.pointer.clone(),
            record: prior.record.clone(),
        };
        let prior_inventory = transaction::replacement_inventory(pointer, &previous)?
            .context("cannot verify the original inventory before moving its settings folder")?;
        let size_bound = |entry: &Move| StagedMove {
            reviewed: entry.clone(),
            // This representation is at least as long as either native identity.
            fresh: RootIdentity::Windows {
                volume_serial: u64::MAX,
                file_id: "f".repeat(32),
            },
        };
        let mut record = Record {
            schema: SCHEMA.into(),
            install_id: prior.pointer.install_id,
            prior_digest: prior.pointer.record_sha256,
            prior_inventory,
            operation_id: operation.operation_id,
            operation_digest: files::digest_bytes(&canonical(operation)),
            state: review.state.as_ref().map(size_bound),
            data: review.data.as_ref().map(size_bound),
        };
        ensure!(
            canonical(&record).len() <= LIMIT,
            "the settings recovery record exceeds its size limit"
        );

        let mut stages = [None, None];
        let write = (|| -> Result<Vec<u8>> {
            for (entry, stage) in [review.state.as_ref(), review.data.as_ref()]
                .into_iter()
                .zip(&mut stages)
            {
                if let Some(entry) = entry {
                    *stage = Some(entry.prepare_stage(operation.operation_id)?);
                }
            }
            [record.state, record.data] = stages.clone();
            let bytes = canonical(&record);
            write_private_at(&authority, RECORD, &bytes, LIMIT, false)?;
            Ok(bytes)
        })();
        let bytes = match write {
            Ok(bytes) => bytes,
            Err(error) => {
                let cleanup = (|| -> Result<()> {
                    // A failed or ambiguous publication still owns the staged
                    // directories as soon as any record is visible.
                    if read_private_at(&authority, RECORD, LIMIT)?.is_none() {
                        for stage in stages.iter().flatten() {
                            stage.remove_empty_stage(operation.operation_id)?;
                        }
                    }
                    Ok(())
                })();
                return Err(with_recovery_error(error, cleanup));
            }
        };
        let pending = Self {
            authority,
            path: parent.join(RECORD),
            bytes,
            record,
        };
        if let Err(error) = pending.authority.sync_all() {
            return Err(with_recovery_error(error.into(), pending.rollback()));
        }
        Ok(Some(pending))
    }

    /// Keep the record until admission durably names the new roots and the
    /// receipt names the old ones. Any failed pre-admission move is rolled back.
    pub(super) fn advance(&self) -> Result<()> {
        self.advance_observing(|point| {
            #[cfg(all(test, windows))]
            in_place_journey::settings_checkpoint(point)?;
            #[cfg(all(test, target_os = "macos"))]
            mac_settings_journey::interrupt_at(point);
            let _ = point;
            Ok(())
        })
    }

    pub(super) fn advance_observing(
        &self,
        mut checkpoint: impl FnMut(&str) -> Result<()>,
    ) -> Result<()> {
        checkpoint("record-written")?;
        let moves = self.moves().collect::<Vec<_>>();
        for entry in &moves {
            let parent = entry.reviewed.open_parent()?;
            entry.reviewed.require_ready(&parent)?;
            #[cfg(windows)]
            entry.reviewed.require_renameable()?;
        }
        for (index, entry) in moves.iter().enumerate() {
            let parent = entry.reviewed.open_parent()?;
            let (original, backup) = entry.reviewed.names()?;
            publish(&parent, original, backup)?;
            checkpoint(if index == 0 {
                "first-rename"
            } else {
                "second-rename"
            })?;
        }
        for entry in &moves {
            let parent = entry.reviewed.open_parent()?;
            publish(
                &parent,
                &entry.reviewed.stage_name(self.record.operation_id),
                entry.reviewed.names()?.0,
            )?;
        }
        checkpoint("new-folders")?;
        Ok(())
    }

    pub(super) fn rollback(&self) -> Result<()> {
        // Prove every leg can return before modifying the first name.
        let entries = self
            .moves()
            .map(|entry| {
                let parent = entry.reviewed.open_parent()?;
                let (live, saved) = entry.reviewed.names()?;
                let stage = entry.reviewed.stage_name(self.record.operation_id);
                let current = observe(&parent, live)?;
                let backup = observe(&parent, saved)?;
                let staged = observe(&parent, &stage)?;
                let fresh = |folder: Option<&OpenedDirectory>, path: &Path| -> Result<bool> {
                    folder.map_or(Ok(false), |folder| {
                        Ok(transaction::native(folder)? == entry.fresh
                            && fs::read_dir(path)?.next().is_none())
                    })
                };
                let old = |folder: Option<&OpenedDirectory>| -> Result<bool> {
                    folder.map_or(Ok(false), |folder| {
                        Ok(transaction::native(folder)? == entry.reviewed.original)
                    })
                };
                let old_present = old(current.as_ref())?;
                let saved_old = old(backup.as_ref())?;
                let fresh_live = fresh(current.as_ref(), &entry.reviewed.path)?;
                let fresh_staged =
                    fresh(staged.as_ref(), &entry.reviewed.path.with_file_name(&stage))?;
                ensure!(
                    (old_present && !saved_old || saved_old && (current.is_none() || fresh_live))
                        && (staged.is_none() || fresh_staged)
                        && !(fresh_live && fresh_staged),
                    "an original or recovery folder was replaced or is in use"
                );
                Ok((
                    parent,
                    live,
                    saved,
                    stage,
                    fresh_live,
                    fresh_staged,
                    saved_old,
                ))
            })
            .collect::<Result<Vec<_>>>();
        let entries = entries.with_context(|| format!("Setup could not restore the settings folders. Leave {} in place and run Setup again after closing programs using the folders.", display_path(&self.path)))?;
        for (parent, live, saved, stage, fresh_live, fresh_staged, saved_old) in
            entries.into_iter().rev()
        {
            // Moving the proved empty folder out of the way avoids an
            // intermediate name with competing contents. Never merge.
            if fresh_live {
                publish(&parent, live, &stage)?;
            }
            if saved_old {
                publish(&parent, saved, live)?;
                #[cfg(all(test, target_os = "macos"))]
                mac_settings_journey::interrupt_at("restore-rename");
            }
            if fresh_staged || fresh_live {
                let empty = parent.open_child(&stage)?;
                let identity = empty.identity()?;
                drop(empty);
                effects::program_files::remove_verified_empty_child(&parent, &stage, identity)?;
            }
        }
        self.clear()
    }

    pub(super) fn require_admitted(
        &self,
        active: Option<&airk_core::install_record::setup_recovery::active::ActiveSetup>,
    ) -> Result<()> {
        let next = if cfg!(target_os = "macos") {
            "In Install AIRK, click Restore Folders. In Terminal, run /bin/bash \"<image>/Install AIRK.command\" --restore-settings, using the path to the open disk image."
        } else if cfg!(target_os = "linux") {
            "From the extracted installer folder, run ./install.sh --restore-settings before trying again."
        } else {
            "Open the same installer to restore the original folders before trying again."
        };
        ensure!(
            active.is_some_and(|active| self.selected_by(active)),
            "settings_reset_interrupted: Setup stopped while keeping the earlier settings. {next} Recovery record: {}",
            display_path(&self.path)
        );
        Ok(())
    }

    pub(super) fn leftovers(&self) -> impl Iterator<Item = (&Path, &'static str)> {
        [
            (&self.record.state, LEFT_SETTINGS),
            (&self.record.data, LEFT_INDEXES),
        ]
        .into_iter()
        .filter_map(|(entry, reason)| {
            entry
                .as_ref()
                .map(|entry| (entry.reviewed.destination(), reason))
        })
    }

    fn moves(&self) -> impl DoubleEndedIterator<Item = &StagedMove> {
        self.record.state.iter().chain(&self.record.data)
    }

    pub(super) fn archive(&self) -> Result<()> {
        self.archive_record().map_err(|error| {
            let full = error.chain().any(|cause| {
                cause.downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == ErrorKind::StorageFull)
            });
            let guidance = if full {
                "The disk is full. Free some space, then run Setup or removal again."
            } else {
                "Keep the recovery record and earlier folders in place, then run Setup or removal again."
            };
            error.context(format!(
                "Setup finished the earlier settings change, but could not save its recovery history. {guidance} Recovery record: {}",
                display_path(&self.path)
            ))
        })
    }

    fn archive_record(&self) -> Result<()> {
        #[cfg(all(test, windows))]
        in_place_journey::interrupt_after("settings-before-archive")?;
        let history = match observe(&self.authority, OsStr::new(HISTORY))? {
            Some(history) => history,
            None => airk_ipc::endpoint::create_root_at(&self.authority, OsStr::new(HISTORY))?,
        };
        let name = format!("{}.json", self.record.operation_id);
        match read_private_at(&history, &name, LIMIT)? {
            Some(bytes) => ensure!(
                bytes == self.bytes,
                "different settings reset history already exists"
            ),
            None => {
                #[cfg(all(test, windows))]
                in_place_journey::settings_checkpoint("settings-write-history")?;
                write_private_at(&history, &name, &self.bytes, LIMIT, false)?;
            }
        }
        history.sync_all()?;
        #[cfg(all(test, windows))]
        in_place_journey::interrupt_after("settings-before-clear")?;
        self.clear()
    }

    fn clear(&self) -> Result<()> {
        remove_private_at(&self.authority, RECORD, &self.bytes)?;
        self.authority.sync_all()?;
        Ok(())
    }
}

/// Finish custody for an already-settled reset before another writer can
/// replace its active owner. Reviews never take this path.
pub(super) fn archive_settled(
    pointer: &Path,
    _lock: &airk_ipc::private_record::PrivateLock,
) -> Result<()> {
    use airk_core::install_record::setup_recovery::active::Stage;

    let Some(pending) = Pending::load(pointer)? else {
        return Ok(());
    };
    let Some((active, _)) = transaction::read_active(pointer)? else {
        return Ok(());
    };
    if active.stage != Stage::Settled || !pending.selected_by(&active) {
        return Ok(());
    }
    ensure!(
        active
            .authority_root
            .matches_live(&transaction::native(&pending.authority)?),
        "setup_owner_refused: authority directory name was rebound"
    );
    transaction::verify_settled_placement_roots(&active)?;
    let receipt = files::read_receipt(
        Path::new(&active.operation.locations.state),
        &active.operation.operation_id,
    )?
    .context("settled settings setup receipt is missing")?;
    active
        .validate_settlement(&receipt)
        .map_err(|error| anyhow::anyhow!("setup_owner_refused: {}", error.code()))?;
    pending.archive()
}

pub(super) fn previous_settings_folders(
    pointer: &Path,
    install_id: Incarnation,
) -> Result<Vec<PathBuf>> {
    let Some(parent) = pointer.parent() else {
        return Ok(Vec::new());
    };
    let path = parent.join(HISTORY);
    let history = match OpenedDirectory::open(&path) {
        Ok(history) => history,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    airk_ipc::endpoint::require_private_directory_handle(history.as_file())?;
    let mut folders = Vec::new();
    // Archived entries only inform the removal report. An unverified entry
    // contributes no paths and cannot prevent a removal of the current roots.
    for entry in fs::read_dir(&path)?.take(1024).flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(Some(bytes)) = read_private_at(&history, &name, LIMIT) else {
            continue;
        };
        let Ok(record) = serde_json::from_slice::<Record>(&bytes) else {
            continue;
        };
        if record.schema != SCHEMA
            || record.install_id != install_id
            || canonical(&record) != bytes
            || name != format!("{}.json", record.operation_id)
        {
            continue;
        }
        folders.extend(
            record
                .state
                .iter()
                .chain(&record.data)
                .filter(|item| fs::symlink_metadata(&item.reviewed.destination).is_ok())
                .map(|item| item.reviewed.destination.clone()),
        );
    }
    folders.sort();
    folders.dedup();
    Ok(folders)
}

pub(super) fn completed_text(
    version: &str,
    receipt: &SetupReceipt,
    newline: &str,
) -> Option<String> {
    let folders = saved_folders_text(receipt.leftovers.iter(), newline)?;
    Some(format!(
        "AIRK {version} is installed and uses new settings.{newline}{folders}"
    ))
}

fn folder_summary(folders: &[(&str, String)], verb: &str, newline: &str) -> String {
    let mut text = String::new();
    match folders.len() {
        0 => {}
        1 => text.push_str(&format!(
            "Setup {verb} the earlier folder under this new name:{newline}"
        )),
        _ => text.push_str(&format!(
            "Setup {verb} the earlier folders under these new names:{newline}"
        )),
    }
    for (label, path) in folders {
        let path: String = path
            .chars()
            .map(|ch| {
                if leftovers::is_layout_control(ch) {
                    ' '
                } else {
                    ch
                }
            })
            .collect();
        text.push_str(&format!("  {label}: {path}{newline}"));
    }
    text.push_str(NEXT_STEPS);
    match folders.len() {
        0 => {}
        1 => {
            text.push(' ');
            text.push_str(EARLIER_FOLDER_SPACE);
        }
        _ => {
            text.push(' ');
            text.push_str(EARLIER_FOLDERS_SPACE);
        }
    }
    text.push_str(newline);
    text
}

pub(super) fn saved_folder_label(reason: &str) -> Option<&'static str> {
    match reason {
        LEFT_SETTINGS => Some("Settings"),
        LEFT_INDEXES => Some("Indexes"),
        LEGACY_LEFT_REASON => Some("Earlier folder"),
        _ => None,
    }
}

pub(super) fn saved_folders_text<'a>(
    notices: impl Iterator<Item = &'a Leftover>,
    newline: &str,
) -> Option<String> {
    let mut folders: Vec<_> = notices
        .filter_map(|notice| {
            saved_folder_label(&notice.reason).map(|label| (label, notice.item.clone()))
        })
        .collect();
    folders.sort_by_key(|(label, _)| *label != "Settings");
    (!folders.is_empty()).then(|| folder_summary(&folders, "kept", newline))
}

pub(super) fn was_reset(receipt: &SetupReceipt) -> bool {
    receipt
        .leftovers
        .iter()
        .any(|notice| saved_folder_label(&notice.reason).is_some())
}

pub(super) fn restore(
    pointer: &Path,
    path: &Path,
    request: &SetupOperation,
    host: Host,
    clock: Clock,
) -> Result<()> {
    // This is normally a no-op. Review invocations never call this mode.
    let Some(_) = Pending::load(pointer)? else {
        return Ok(());
    };
    let lock = files::lock().map_err(|error| {
        if matches!(
            error.downcast_ref::<std::fs::TryLockError>(),
            Some(std::fs::TryLockError::WouldBlock)
        ) {
            anyhow::anyhow!("another AIRK Service setup or uninstall is running for this user")
        } else {
            error
        }
    })?;
    archive_settled(pointer, &lock)?;
    let Some(pending) = Pending::load(pointer)? else {
        return Ok(());
    };
    if transaction::read_active(pointer)?.is_some_and(|(active, _)| pending.selected_by(&active)) {
        // Existing placement recovery owns all later steps.
        return Ok(());
    }
    SetupOperation::decode(&files::read_operation(path)?, clock())
        .map_err(|error| anyhow::anyhow!("setup_operation_refused: {}", error.code()))?;
    let inventory = files::read_inventory(
        &path.with_file_name(INVENTORY_FILE),
        request.payload_inventory_sha256,
    )?;
    let (image, digest) = own_image()?;
    let prior = files::read_installation_at_pointer(pointer, false)?
        .context("the original AIRK record could not be verified before settings recovery")?;
    authorize_image(
        request,
        &inventory,
        Some(&prior),
        if plan::removes(request.kind) {
            SetupMode::AdmitRemoval
        } else {
            SetupMode::Prepare
        },
        &image,
        digest,
        false,
    )?;
    ensure!(
        plan::removes(request.kind) || in_place::same_package(host, request, &prior.record),
        "the original AIRK requires its installer to restore the settings folders"
    );
    pending.verify_prior(&prior)?;
    pending.rollback()?;
    if plan::removes(request.kind) {
        eprintln!("Setup restored the original folders before removal.");
    } else {
        eprintln!(
            "Setup restored the original folders after an interrupted settings change. Review setup again before continuing."
        );
    }
    Ok(())
}

impl StagedMove {
    fn remove_empty_stage(&self, operation: Incarnation) -> Result<()> {
        let parent = self.reviewed.open_parent()?;
        let name = self.reviewed.stage_name(operation);
        let child = parent.open_child(&name)?;
        ensure!(
            transaction::native(&child)? == self.fresh,
            "staged settings folder changed"
        );
        let identity = child.identity()?;
        drop(child);
        effects::program_files::remove_verified_empty_child(&parent, &name, identity)
    }
}

impl Move {
    pub(super) fn observe(path: &Path, suffix: &str) -> Result<Self> {
        files::owned_folder(path)?;
        let parent_name = path.parent().context("settings folder parent missing")?;
        files::safe_parent(parent_name)?;
        let parent = OpenedDirectory::open(parent_name)?;
        let name = path.file_name().context("settings folder name missing")?;
        let original = parent.open_child(name)?;
        let mut saved = name.to_os_string();
        saved.push(suffix);
        let result = Self {
            path: path.into(),
            destination: parent_name.join(saved),
            parent: transaction::native(&parent)?,
            original: transaction::native(&original)?,
        };
        ensure!(
            result.same_volume_as(&result.parent),
            "a settings folder is a separate drive or mount"
        );
        result.require_ready(&parent)?;
        Ok(result)
    }

    pub(super) fn same_volume_as(&self, other: &RootIdentity) -> bool {
        match (&self.original, other) {
            (
                RootIdentity::Windows {
                    volume_serial: a, ..
                },
                RootIdentity::Windows {
                    volume_serial: b, ..
                },
            ) => a == b,
            (RootIdentity::Unix { device: a, .. }, RootIdentity::Unix { device: b, .. }) => a == b,
            _ => false,
        }
    }

    pub(super) fn destination(&self) -> &Path {
        &self.destination
    }

    fn prepare_stage(&self, operation: Incarnation) -> Result<StagedMove> {
        let parent = self.open_parent()?;
        let name = self.stage_name(operation);
        let fresh = match observe(&parent, &name)? {
            Some(fresh) => fresh,
            None => airk_ipc::endpoint::create_root_at(&parent, &name)?,
        };
        airk_ipc::endpoint::require_private_directory_handle(fresh.as_file())?;
        ensure!(
            fs::read_dir(self.path.with_file_name(&name))?
                .next()
                .is_none()
                && fresh.identity()? == parent.open_child(&name)?.identity()?,
            "the staging folder {} is in use. Leave it in place and contact AIRK support",
            display_path(&self.path.with_file_name(&name))
        );
        let staged = StagedMove {
            reviewed: self.clone(),
            fresh: transaction::native(&fresh)?,
        };
        if let Err(error) = parent.sync_all() {
            drop(fresh);
            return Err(with_recovery_error(
                error.into(),
                staged.remove_empty_stage(operation),
            ));
        }
        Ok(staged)
    }

    fn stage_name(&self, id: Incarnation) -> std::ffi::OsString {
        let path = self.path.to_string_lossy();
        let digest = files::digest_bytes(path.as_bytes()).to_string();
        format!(".airk-settings-reset-{id}-{}", &digest[..12]).into()
    }

    fn names(&self) -> Result<(&OsStr, &OsStr)> {
        let live = self
            .path
            .file_name()
            .context("settings folder name missing")?;
        let saved = self
            .destination
            .file_name()
            .context("recovery folder name missing")?;
        ensure!(
            self.path.parent() == self.destination.parent()
                && saved
                    .to_str()
                    .zip(live.to_str())
                    .is_some_and(|(saved, live)| {
                        saved
                            .strip_prefix(live)
                            .is_some_and(|suffix| suffix.starts_with(".previous-"))
                    }),
            "recovery record names an invalid destination"
        );
        Ok((live, saved))
    }

    fn open_parent(&self) -> Result<OpenedDirectory> {
        let parent = self
            .path
            .parent()
            .context("settings folder parent missing")?;
        files::safe_parent(parent)?;
        let parent = OpenedDirectory::open(parent)?;
        ensure!(
            transaction::native(&parent)? == self.parent,
            "a settings folder parent changed"
        );
        Ok(parent)
    }

    fn require_ready(&self, parent: &OpenedDirectory) -> Result<()> {
        let (live, saved) = self.names()?;
        let source = observe(parent, live)?.context("original settings folder is missing")?;
        ensure!(
            transaction::native(&source)? == self.original,
            "original settings folder changed"
        );
        ensure!(
            observe(parent, saved)?.is_none(),
            "The recovery folder {} already exists. Move it away and run Setup again.",
            display_path(&self.destination)
        );
        Ok(())
    }

    #[cfg(windows)]
    fn require_renameable(&self) -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        let options = |path: &Path| -> Result<()> {
            fs::OpenOptions::new()
                .access_mode(DELETE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .with_context(|| {
                    format!(
                        "Close the program using {} and try Setup again.",
                        display_path(path)
                    )
                })?;
            Ok(())
        };
        options(&self.path)?;
        for name in files::list_files(&self.path)? {
            options(&self.path.join(name))?;
        }
        Ok(())
    }
}

fn observe(parent: &OpenedDirectory, name: &OsStr) -> Result<Option<OpenedDirectory>> {
    match parent.open_child(name) {
        Ok(folder) => {
            airk_ipc::endpoint::require_private_directory_handle(folder.as_file())?;
            Ok(Some(folder))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn with_recovery_error(error: anyhow::Error, cleanup: Result<()>) -> anyhow::Error {
    match cleanup {
        Ok(()) => error,
        Err(recovery) => {
            anyhow::anyhow!("{error:#}\nSetup could not restore the original folders: {recovery:#}")
        }
    }
}

fn publish(parent: &OpenedDirectory, from: &OsStr, to: &OsStr) -> Result<()> {
    parent.publish_new_to(from, parent, to)?;
    parent.sync_all()?;
    Ok(())
}

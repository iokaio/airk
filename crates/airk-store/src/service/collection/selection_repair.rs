// SPDX-License-Identifier: Apache-2.0
//! Re-establish an empty, owned selection before an explicit rebuild starts.
use super::*;
use std::fmt;

/// Values independently reconstructed from the current registry for the
/// damaged selection. The previous inspection's digest still has to match.
pub struct RecoveryPreferences {
    pub roots: Option<Vec<u8>>,
    pub scan_limits: Option<Vec<u8>>,
    pub generated_files: Option<GeneratedFilesDefault>,
}

#[derive(Debug)]
pub struct SelectionSettingsUnverified(pub &'static str);

impl fmt::Display for SelectionSettingsUnverified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "AIRK could not verify the saved settings of this index ({}), so it did not rebuild it. Remove the folder, then add it again with a new name.",
            self.0
        )
    }
}
impl std::error::Error for SelectionSettingsUnverified {}

type Preferences = Vec<(&'static str, Vec<u8>)>;

/// Identity of the historical settings-free index. Used only after the
/// registry has verified that there are no additional roots or exclusions.
pub(in crate::service) fn empty_settings_digest() -> Sha256Digest {
    settings_id(&[])
}

impl RecoveryPreferences {
    /// Recognize canonical and historical encodings by the inspected digest.
    /// A historical index can omit roots.json when it has no aliases.
    pub(in crate::service) fn recognize_saved_encoding(
        self,
        collection: &Collection,
        expected: Sha256Digest,
        no_additional_sources: bool,
    ) -> Result<Self> {
        for roots in [self.roots.as_ref(), None] {
            if roots.is_none() && !no_additional_sources {
                break;
            }
            for generated_files in [None, Some(GeneratedFilesDefault::ON)] {
                let candidate = Self {
                    roots: roots.cloned(),
                    scan_limits: self.scan_limits.clone(),
                    generated_files,
                };
                if settings_id(&candidate.encode(collection)?) == expected {
                    return Ok(candidate);
                }
            }
        }
        Ok(self)
    }

    fn encode(&self, collection: &Collection) -> Result<Preferences> {
        let mut files = Vec::new();
        if let Some(roots) = &self.roots {
            files.push(("roots.json", roots.clone()));
        }
        if let Some(limits) = &self.scan_limits {
            files.push(("scan-limits.json", limits.clone()));
        }
        if let Some(setting) = self.generated_files {
            files.push((GeneratedFilesDefault::FILE, setting.bytes()?));
        }
        for (name, bytes) in &files {
            ensure!(
                bytes.len() <= 262144,
                "recovered preference exceeds its bound"
            );
            settings_capture::validate_envelope(
                name,
                bytes,
                &collection.owner.root,
                &collection.owner.collection,
            )?;
        }
        Ok(files)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RepairStage {
    SlotCreated,
    PreferenceWritten(&'static str),
    SlotReady,
    SelectionWritten,
}

impl Collection {
    /// Only for a pending explicit rebuild of the active registration, after
    /// its source configuration and saved inspection have been verified.
    /// Before publishing, prove damage again under the normal exclusion.
    /// Existing valid selections are not rewritten.
    pub(in crate::service) fn repair_damaged_selection(
        &self,
        fresh: Incarnation,
        inspected: Incarnation,
        expected_settings: Sha256Digest,
        catalog_roots: Option<&[u8]>,
        reconstruct: impl FnOnce() -> Result<Option<RecoveryPreferences>>,
    ) -> Result<bool> {
        self.repair_selection_observed(
            fresh,
            inspected,
            expected_settings,
            catalog_roots,
            reconstruct,
            |_| Ok(()),
        )
    }

    fn repair_selection_observed(
        &self,
        fresh: Incarnation,
        inspected: Incarnation,
        expected_settings: Sha256Digest,
        catalog_roots: Option<&[u8]>,
        reconstruct: impl FnOnce() -> Result<Option<RecoveryPreferences>>,
        mut observe: impl FnMut(RepairStage) -> Result<()>,
    ) -> Result<bool> {
        let _replacement =
            acquire_file(&self.directory, "replacement.lock").map_err(selection_contention)?;
        let _selection = manifest_lock(&self.directory)?;
        let owner: Owner = json(&self.directory.join("service-owner.json"))?;
        ensure!(
            owner_digest(&owner)? == self.binding
                && owner.required_source_policy == self.owner.required_source_policy
                && owner.required_extraction_contract == self.owner.required_extraction_contract,
            "collection owner or its policy changed"
        );
        let receipt_path = self.directory.join("initial-slot.json");
        let receipt = if crate::store_fs::exists(&receipt_path)? {
            let receipt: Initial = json(&receipt_path)?;
            ensure!(
                receipt.version == 140 && receipt.owner == self.binding && receipt.slot == fresh,
                "foreign initial slot receipt"
            );
            Some(receipt)
        } else {
            None
        };
        let previous = match self.manifest_record() {
            Ok(record) => match self.require_slot(record.active) {
                Ok(()) => return Ok(false),
                Err(error) if error.is::<SelectionDamage>() => Some(record),
                Err(error) => return Err(error),
            },
            Err(error)
                if error.is::<SelectionDamage>() || receipt.is_some() && missing_path(&error) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        let (epoch, retired) = if let Some(previous) = previous {
            ensure!(
                previous.active == inspected,
                SelectionSettingsUnverified("the selected copy")
            );
            (
                previous
                    .epoch
                    .checked_add(1)
                    .context("service selection epoch exhausted")?,
                previous.retired,
            )
        } else {
            (1, Vec::new())
        };
        ensure!(
            !crate::store_fs::exists(&self.directory.join("replacement.json"))?,
            "unfinished index replacement requires owning recovery"
        );
        ensure!(fresh != inspected, "replacement must use a new incarnation");

        // All incarnations share the collection's logical writer advisory.
        // No current index is opened when reading the witnessed settings.
        let old = match self.require_slot(inspected) {
            Ok(()) => Some(self.context_store(self.slot(inspected))?),
            Err(error) if error.is::<SelectionDamage>() => None,
            Err(error) => return Err(error),
        };
        let owned = self.context_store(self.directory.clone())?;
        let _writer = old
            .as_ref()
            .unwrap_or(&owned)
            .existing_writer_exclusion()
            .map_err(selection_contention)?;

        let target = receipt.as_ref().map_or(fresh, |receipt| receipt.slot);
        ensure!(
            retired.iter().all(|entry| entry.slot != target),
            "repair slot is already retired"
        );
        let slot = if let Some(receipt) = receipt {
            ensure!(
                receipt.slot != inspected,
                "repair receipt references the damaged selection"
            );
            self.require_slot(receipt.slot)?;
            let stage = self.context_store(self.slot(receipt.slot))?;
            ensure!(
                settings_id(&captured_preferences(&stage, &self.owner.root)?) == expected_settings,
                SelectionSettingsUnverified("the incomplete repair copy")
            );
            receipt.slot
        } else {
            let verified = if let Some(old) = &old {
                match old.check_index_format(&self.owner.root, &self.owner.collection) {
                    Ok(()) => (),
                    Err(error) if crate::index::is_corrupt_index_error(&error) => (),
                    Err(error) => return Err(error),
                }
                captured_preferences(old, &self.owner.root)
                    .ok()
                    .filter(|files| settings_id(files) == expected_settings)
            } else {
                None
            };
            let files = match verified {
                Some(files) => {
                    if let Some(catalog_roots) = catalog_roots {
                        let roots = |value: Option<&[u8]>| -> Result<_> {
                            value
                                .map(serde_json::from_slice::<crate::roots::RootConfig>)
                                .transpose()
                                .map(|config| {
                                    config.map_or_else(Default::default, |config| config.roots)
                                })
                                .map_err(Into::into)
                        };
                        let retained = files
                            .iter()
                            .find(|(name, _)| *name == "roots.json")
                            .map(|(_, bytes)| bytes.as_slice());
                        ensure!(
                            roots(retained)? == roots(Some(catalog_roots))?,
                            SelectionSettingsUnverified("source folders")
                        );
                    }
                    files
                }
                None => {
                    let files = reconstruct()?
                        .ok_or(SelectionSettingsUnverified("the former index's settings"))?
                        .encode(self)
                        .map_err(|_| SelectionSettingsUnverified("the saved settings files"))?;
                    ensure!(
                        settings_id(&files) == expected_settings,
                        SelectionSettingsUnverified(
                            "source folders, scan limits, extraction or generated files"
                        )
                    );
                    files
                }
            };
            let parent = self.directory.join("incarnations");
            if !crate::store_fs::exists(&parent)? {
                fs::create_dir(&parent)?;
                crate::store_fs::sync_parent(&self.directory)?;
            }
            ensure!(plain(&parent)?.is_dir(), "invalid incarnation root");
            let stage = self.slot(fresh);
            let quota = self.context_quota()?;
            let reservation = quota.reserve(&self.owner.collection, 1 << 20)?;
            match fs::create_dir(&stage) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    clear_unfinished_preferences(&stage, &files)?;
                }
                Err(error) => return Err(error.into()),
            }
            observe(RepairStage::SlotCreated)?;
            for (name, bytes) in &files {
                let mut writer = reservation.create_file(stage.join(name))?;
                writer.write_all(bytes)?;
                writer.sync_all()?;
                observe(RepairStage::PreferenceWritten(name))?;
            }
            crate::store_fs::sync_parent(&stage)?;
            crate::store_fs::sync_parent(&parent)?;
            let store = self.context_store(stage)?;
            ensure!(
                settings_id(&captured_preferences(&store, &self.owner.root)?) == expected_settings,
                SelectionSettingsUnverified("the new index's settings")
            );
            write(
                self,
                "initial-slot.json",
                &Initial {
                    version: 140,
                    owner: self.binding,
                    slot: fresh,
                },
            )?;
            fresh
        };
        observe(RepairStage::SlotReady)?;
        write(
            self,
            "active.json",
            &Manifest {
                version: 140,
                owner: self.binding,
                epoch,
                active: slot,
                retired,
                last_rebuild: None,
            },
        )?;
        observe(RepairStage::SelectionWritten)?;
        fs::remove_file(receipt_path)?;
        crate::store_fs::sync_parent(&self.directory)?;
        Ok(true)
    }
}

fn selection_contention(error: anyhow::Error) -> anyhow::Error {
    if only_busy(&error) {
        error.context(SelectionContention)
    } else {
        error
    }
}

/// The job's deterministic slot was already proved unlisted under the
/// manifest lock. It can contain only prefixes of this job's saved settings.
fn clear_unfinished_preferences(stage: &Path, expected: &Preferences) -> Result<()> {
    let unverified = || SelectionSettingsUnverified("the incomplete repair copy");
    use crate::store_fs::{SetupDirectory, SetupFileMode};
    let parent =
        SetupDirectory::open_canonical(stage.parent().context("incarnation root missing")?)?;
    let directory = parent.open_dir(stage.file_name().context("repair slot missing")?)?;
    ensure!(
        parent.identity()?.0 == directory.identity()?.0,
        unverified()
    );
    let mut owned = Vec::new();
    for entry in directory.entries()? {
        let name = entry?;
        let (_, bytes) = expected
            .iter()
            .find(|(expected, _)| name == *expected)
            .ok_or_else(unverified)?;
        let file = directory.open_file(&name, SetupFileMode::Read)?;
        ensure!(file.metadata()?.len() <= bytes.len() as u64, unverified());
        let mut written = Vec::new();
        (&file)
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut written)?;
        ensure!(bytes.starts_with(&written), unverified());
        owned.push((name, file));
    }
    for (name, file) in owned {
        directory.remove_file_if_identity(&name, &file)?;
    }
    directory.sync()
}

fn captured_preferences(store: &FileStore, root: &str) -> Result<Preferences> {
    Ok(settings_capture::capture_files(store, root)?
        .into_iter()
        .filter_map(|(name, bytes)| bytes.map(|bytes| (name, bytes)))
        .collect())
}

#[cfg(test)]
mod tests;

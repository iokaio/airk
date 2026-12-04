// SPDX-License-Identifier: Apache-2.0
//! Config5 uses the SAME authenticated CAS path/lock, with retained exact config3 and
//! config4 bytes.
use super::*;
use airk_core::arbiter::{
    Profile,
    device::{DeviceCatalog, DeviceCatalogBinding, DeviceConfiguration},
};
use anyhow::Context;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Write};
#[derive(Clone, Debug)]
pub struct ConfigurationBindingObservation {
    pub binding: DeviceCatalogBinding,
    pub revision: u64,
    pub configuration_sha256: Sha256Digest,
}
/// Native-only transition data, not a serialized permission. The owner supplies
/// authenticated compiled snapshots and the live authorization predicate.
pub struct CatalogRebindRequest<'a, 'old, 'new> {
    pub expected_revision: u64,
    pub expected_configuration: Sha256Digest,
    pub expected_old: &'a DeviceCatalogBinding,
    pub old_catalog: &'a DeviceCatalog,
    pub new_catalog: &'a DeviceCatalog,
    pub resolve_old: &'a dyn Fn(Sha256Digest) -> Option<&'old Profile>,
    pub resolve_new: &'a dyn Fn(Sha256Digest) -> Option<&'new Profile>,
    pub authorize: &'a dyn Fn(&DeviceCatalogBinding, &DeviceCatalogBinding) -> Result<()>,
}
pub struct DeviceConfigurationStore<'a> {
    owner: &'a ConfigurationStore,
    binding: DeviceCatalogBinding,
}
impl ConfigurationStore {
    pub fn device(&self, binding: DeviceCatalogBinding) -> DeviceConfigurationStore<'_> {
        DeviceConfigurationStore {
            owner: self,
            binding,
        }
    }
}
fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}
fn bounded(file: &File) -> Result<Vec<u8>> {
    ensure!(
        file.metadata()?.len() <= airk_core::arbiter::MAX_CONFIGURATION_BYTES as u64,
        "device configuration byte limit"
    );
    let mut bytes = Vec::new();
    file.take(airk_core::arbiter::MAX_CONFIGURATION_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= airk_core::arbiter::MAX_CONFIGURATION_BYTES,
        "device configuration grew"
    );
    Ok(bytes)
}
fn require_current_schema(bytes: &[u8]) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Header {
        schema: String,
    }
    let header: Header = serde_json::from_slice(bytes)?;
    ensure!(
        header.schema == airk_core::arbiter::device::DEVICE_CONFIGURATION_SCHEMA,
        "unknown Arbiter configuration schema; original bytes preserved"
    );
    Ok(())
}

impl DeviceConfigurationStore<'_> {
    fn disabled(&self) -> DeviceConfiguration {
        DeviceConfiguration::disabled(
            self.owner.installation,
            self.owner.catalog,
            self.binding.clone(),
        )
    }
    fn read(
        &self,
        directory: &SetupDirectory,
    ) -> Result<(DeviceConfiguration, Option<File>, Vec<u8>)> {
        let file = match directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read) {
            Ok(file) => file,
            Err(error) if missing(&error) => {
                ensure!(
                    !self.owner.has_legacy_state()?,
                    "retained v1/v2 requires explicit disabled initialization"
                );
                return Ok((self.disabled(), None, Vec::new()));
            }
            Err(error) => return Err(error),
        };
        let bytes = bounded(&file)?;
        require_current_schema(&bytes)?;
        let value = DeviceConfiguration::decode(
            &bytes,
            self.owner.installation,
            self.owner.catalog,
            &self.binding,
        )?;
        Ok((value, Some(file), bytes))
    }
    /// Diagnostic metadata ONLY. It chooses no catalog and returns no active
    /// configuration/permission. Native owner must find this binding in its
    /// authenticated compiled transition inventory before calling rebind_checked.
    pub fn inspect_device_binding(&self) -> Result<Option<ConfigurationBindingObservation>> {
        let directory = match self.owner.root.open_dir(OsStr::new(DIRECTORY)) {
            Ok(directory) => directory,
            Err(error) if missing(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        let file = match directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read) {
            Ok(file) => file,
            Err(error) if missing(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        let raw = bounded(&file)?;
        require_current_schema(&raw)?;
        let value: DeviceConfiguration = serde_json::from_slice(&raw)?;
        value.validate()?;
        ensure!(
            value.installation == self.owner.installation
                && value.catalog == self.owner.catalog
                && value.canonical_bytes()? == raw,
            "diagnostic binding observation is foreign/noncanonical"
        );
        Ok(Some(ConfigurationBindingObservation {
            binding: value.device_catalog,
            revision: value.revision,
            configuration_sha256: digest(&raw),
        }))
    }
    /// Positive absence plus retained v1/v2 only. This is a non-writable
    /// initialization observation, never a substitute for corrupt/current3 data.
    pub fn initialization_status(
        &self,
        check: impl Fn() -> Result<()>,
    ) -> Result<Option<airk_core::arbiter::InitializationStatus>> {
        check()?;
        let _writer = self
            .owner
            .writer
            .try_lock()
            .map_err(|_| anyhow::anyhow!("initialization observation busy"))?;
        check()?;
        match self.owner.root.open_dir(OsStr::new(DIRECTORY)) {
            Ok(directory) => {
                match directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read) {
                    Ok(_) => {
                        check()?;
                        return Ok(None);
                    }
                    Err(error) if missing(&error) => {}
                    Err(error) => return Err(error),
                }
            }
            Err(error) if missing(&error) => {}
            Err(error) => return Err(error),
        }
        if !self.owner.has_legacy_state()? {
            check()?;
            return Ok(None);
        }
        let actual_legacy_digest = self.owner.legacy_configuration_digest()?;
        check()?;
        Ok(Some(airk_core::arbiter::InitializationStatus {actual_legacy_digest,
            reason:"Retained v1/v2 state requires explicit new disabled configuration; prior consent is not adopted".into()}))
    }
    /// Reads current configuration and never changes the stored document.
    pub fn load(&self) -> Result<DeviceConfiguration> {
        match self.owner.root.open_dir(OsStr::new(DIRECTORY)) {
            Ok(directory) => Ok(self.read(&directory)?.0),
            Err(error) if missing(&error) => {
                ensure!(
                    !self.owner.has_legacy_state()?,
                    "retained v1/v2 requires explicit disabled initialization"
                );
                Ok(self.disabled())
            }
            Err(error) => Err(error),
        }
    }
    fn lock(directory: &SetupDirectory) -> Result<File> {
        let lock = match directory
            .open_file(OsStr::new("configuration.lock"), SetupFileMode::CreateNew)
        {
            Ok(file) => file,
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::AlreadyExists) =>
            {
                directory.open_file(OsStr::new("configuration.lock"), SetupFileMode::ReadWrite)?
            }
            Err(error) => return Err(error),
        };
        ensure!(
            lock.metadata()?.len() == 0,
            "invalid Arbiter configuration lock"
        );
        lock.try_lock()
            .context("Arbiter configuration writer active")?;
        Ok(lock)
    }
    fn sync_retained(file: &File) -> Result<()> {
        file.sync_all()
            .context("retained configuration file fsync failed")
    }
    fn retain(
        directory: &SetupDirectory,
        name: &OsStr,
        bytes: &[u8],
        sync: &impl Fn(&File) -> Result<()>,
    ) -> Result<File> {
        let file = match directory.open_file(name, SetupFileMode::CreateNew) {
            Ok(mut file) => {
                file.write_all(bytes)?;
                file
            }
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::AlreadyExists) =>
            {
                // ReadWrite is needed for FlushFileBuffers on Windows; exact bytes
                // and owner-private/no-follow custody still precede the common fsync.
                let file = directory.open_file(name, SetupFileMode::ReadWrite)?;
                ensure!(
                    bounded(&file)? == bytes,
                    "conflicting retained Arbiter bytes preserved"
                );
                file
            }
            Err(error) => return Err(error),
        };
        sync(&file)?;
        Ok(file)
    }
    fn publish(
        &self,
        directory: &SetupDirectory,
        value: &DeviceConfiguration,
        prior: Option<&File>,
        check: &impl Fn() -> Result<()>,
    ) -> Result<DeviceConfiguration> {
        self.publish_synced(directory, value, prior, check, &Self::sync_retained)
    }
    fn publish_synced(
        &self,
        directory: &SetupDirectory,
        value: &DeviceConfiguration,
        prior: Option<&File>,
        check: &impl Fn() -> Result<()>,
        retention_sync: &impl Fn(&File) -> Result<()>,
    ) -> Result<DeviceConfiguration> {
        let bytes = value.canonical_bytes()?;
        check()?;
        let name = format!("device-configuration-{}.part", value.revision);
        let stage = Self::retain(directory, OsStr::new(&name), &bytes, retention_sync)?;
        check()?;
        if let Some(prior) = prior {
            directory.replace_file(OsStr::new(&name), &stage, OsStr::new(CONFIGURATION), prior)?;
        } else {
            directory.publish_no_replace(
                OsStr::new(&name),
                &stage,
                directory,
                OsStr::new(CONFIGURATION),
            )?;
        }
        directory.sync()?;
        let (observed, _, _) = self.read(directory)?;
        ensure!(
            observed == *value,
            "device configuration changed during publication"
        );
        Ok(observed)
    }
    /// Native automatic-upgrade only. Old/new catalog objects and descriptor
    /// resolvers must come from the authenticated compiled compatibility owner;
    /// no public ManagementRequest accepts those snapshots or this predicate.
    pub fn rebind_checked(
        &self,
        request: CatalogRebindRequest<'_, '_, '_>,
        check: impl Fn() -> Result<()>,
    ) -> Result<DeviceConfiguration> {
        let CatalogRebindRequest {
            expected_revision,
            expected_configuration,
            expected_old,
            old_catalog,
            new_catalog,
            resolve_old,
            resolve_new,
            authorize,
        } = request;
        let _writer = self
            .owner
            .writer
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter writer poisoned"))?;
        check()?;
        authorize(expected_old, &self.binding)?;
        let directory = self.owner.root.open_dir(OsStr::new(DIRECTORY))?;
        let _lock = Self::lock(&directory)?;
        check()?;
        let source = self.owner.device(expected_old.clone());
        let (current, prior, raw) = source.read(&directory)?;
        ensure!(
            prior.is_some()
                && current.revision == expected_revision
                && digest(&raw) == expected_configuration,
            "configuration changed/missing before catalog rebind"
        );
        let value = current.rebind_catalog(
            expected_old,
            self.binding.clone(),
            old_catalog,
            new_catalog,
            resolve_old,
            resolve_new,
        )?;
        check()?;
        authorize(expected_old, &self.binding)?;
        let archive_name = format!("configuration-v4-{}.retained", expected_configuration);
        let _archive = Self::retain(
            &directory,
            OsStr::new(&archive_name),
            &raw,
            &Self::sync_retained,
        )?;
        directory.sync()?;
        check()?;
        authorize(expected_old, &self.binding)?;
        self.publish(&directory, &value, prior.as_ref(), &|| {
            check()?;
            authorize(expected_old, &self.binding)
        })
    }
    pub fn initialize_checked(
        &self,
        expected_legacy_configuration: Option<Sha256Digest>,
        check: impl Fn() -> Result<()>,
    ) -> Result<DeviceConfiguration> {
        let _writer = self
            .owner
            .writer
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter writer poisoned"))?;
        check()?;
        ensure!(
            self.owner.legacy_configuration_digest()? == expected_legacy_configuration,
            "legacy initialization digest differs"
        );
        let directory = self.owner.root.create_dir(OsStr::new(DIRECTORY))?;
        let _lock = Self::lock(&directory)?;
        match directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read) {
            Ok(_) => {
                let (value, _, _) = self.read(&directory)?;
                check()?;
                return Ok(value);
            }
            Err(error) if missing(&error) => {}
            Err(error) => return Err(error),
        }
        check()?;
        ensure!(
            self.owner.legacy_configuration_digest()? == expected_legacy_configuration,
            "legacy changed during initialization"
        );
        self.publish(&directory, &self.disabled(), None, &check)
    }
    pub fn apply_checked(
        &self,
        expected_revision: u64,
        candidate: &DeviceConfiguration,
        check: impl Fn() -> Result<()>,
    ) -> Result<DeviceConfiguration> {
        candidate.validate()?;
        ensure!(
            candidate.installation == self.owner.installation
                && candidate.catalog == self.owner.catalog
                && candidate.device_catalog == self.binding
                && expected_revision.checked_add(1) == Some(candidate.revision),
            "foreign/nonmonotonic device configuration"
        );
        let _writer = self
            .owner
            .writer
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter writer poisoned"))?;
        check()?;
        let directory = match self.owner.root.open_dir(OsStr::new(DIRECTORY)) {
            Ok(directory) => directory,
            Err(error) if missing(&error) => {
                ensure!(
                    !self.owner.has_legacy_state()?,
                    "retained Arbiter state requires explicit disabled initialization"
                );
                self.owner.root.create_dir(OsStr::new(DIRECTORY))?
            }
            Err(error) => return Err(error),
        };
        let _lock = Self::lock(&directory)?;
        let (current, prior, _) = self.read(&directory)?;
        ensure!(
            current.revision == expected_revision,
            "device configuration revision changed"
        );
        check()?;
        self.publish(&directory, candidate, prior.as_ref(), &check)
    }
    pub fn with_current<T>(
        &self,
        live: impl Fn() -> Result<()>,
        effect: impl FnOnce(&DeviceConfiguration) -> Result<T>,
    ) -> Result<T> {
        live()?;
        let _writer = self
            .owner
            .writer
            .try_lock()
            .map_err(|_| anyhow::anyhow!("device delivery configuration busy"))?;
        live()?;
        let directory = self.owner.root.open_dir(OsStr::new(DIRECTORY))?;
        let lock =
            directory.open_file(OsStr::new("configuration.lock"), SetupFileMode::ReadWrite)?;
        ensure!(
            lock.metadata()?.len() == 0,
            "invalid device configuration lock"
        );
        lock.try_lock_shared()
            .context("device delivery writer active")?;
        live()?;
        let (current, _, _) = self.read(&directory)?;
        live()?;
        effect(&current)
    }
}
#[cfg(test)]
mod tests;

// SPDX-License-Identifier: Apache-2.0
//! Separate opt-in state under the actual service lease. No index format changes.
use super::ServiceLease;
use crate::store_fs::{SetupDirectory, SetupFileMode};
use airk_core::{
    arbiter::Configuration,
    identity::{Incarnation, Sha256Digest},
};
use anyhow::{Result, ensure};
use std::{
    ffi::OsStr,
    io::Read,
    sync::{Arc, Mutex},
};

pub mod device;

const DIRECTORY: &str = "arbiter-v3";
const LEGACY_DIRECTORIES: [&str; 2] = ["arbiter-v1", "arbiter-v2"];
const CONFIGURATION: &str = "configuration.json";

/// The native service adapter must establish its existing owner-private control
/// boundary before construction, exactly as for ServiceModelFiles. No client
/// path, enrollment name or serialized service-role flag supplies that authority.
pub struct ConfigurationStore {
    root: SetupDirectory,
    installation: Sha256Digest,
    catalog: Incarnation,
    writer: Mutex<()>,
    _ownership: Arc<ServiceLease>,
}

fn missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

impl ConfigurationStore {
    pub fn open(
        ownership: Arc<ServiceLease>,
        installation: Sha256Digest,
        catalog: Incarnation,
    ) -> Result<Self> {
        let root = SetupDirectory::open_canonical(ownership.root())?;
        Ok(Self {
            root,
            installation,
            catalog,
            writer: Mutex::new(()),
            _ownership: ownership,
        })
    }

    /// Disabled in-memory policy when no saved device configuration exists.
    /// Active configuration is read through the typed device owner.
    pub fn load(&self) -> Result<Configuration> {
        match self.root.open_dir(OsStr::new(DIRECTORY)) {
            Ok(directory) => match directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read) {
                Ok(_) => anyhow::bail!("saved Arbiter state requires current device configuration"),
                Err(error) if missing(&error) => {}
                Err(error) => return Err(error),
            },
            Err(error) if missing(&error) => {}
            Err(error) => return Err(error),
        }
        ensure!(
            !self.has_legacy_state()?,
            "old Arbiter state requires fresh device initialization"
        );
        Ok(Configuration::disabled(self.installation, self.catalog))
    }

    fn has_legacy_state(&self) -> Result<bool> {
        for name in LEGACY_DIRECTORIES {
            match self.root.open_dir(OsStr::new(name)) {
                Ok(_) => return Ok(true),
                Err(error) if missing(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(false)
    }

    /// Inspect only original bounded configuration bytes through native directory
    /// descriptors. This hash is review evidence, never new consent or custody.
    pub fn legacy_configuration_digest(&self) -> Result<Option<Sha256Digest>> {
        use sha2::{Digest, Sha256};
        let mut observed = None;
        for name in LEGACY_DIRECTORIES {
            let directory = match self.root.open_dir(OsStr::new(name)) {
                Ok(directory) => directory,
                Err(error) if missing(&error) => continue,
                Err(error) => return Err(error),
            };
            let file = match directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read) {
                Ok(file) => file,
                Err(error) if missing(&error) => continue,
                Err(error) => return Err(error),
            };
            ensure!(
                observed.is_none(),
                "Multiple retained Arbiter configurations require explicit original-owner recovery"
            );
            ensure!(
                file.metadata()?.len() <= airk_core::arbiter::MAX_CONFIGURATION_BYTES as u64,
                "Retained Arbiter configuration byte limit"
            );
            let mut bytes = Vec::new();
            (&file)
                .take(airk_core::arbiter::MAX_CONFIGURATION_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= airk_core::arbiter::MAX_CONFIGURATION_BYTES,
                "Retained Arbiter configuration byte limit"
            );
            observed = Some(Sha256Digest::from_bytes(Sha256::digest(&bytes).into()));
        }
        Ok(observed)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        arbiter::{Enrollment, Task, device::{DeviceCatalogBinding, DeviceConfiguration, SelectedModel}},
        identity::Sha256Digest,
        index_catalog::IndexId,
    };
    use std::collections::BTreeSet;

    fn binding() -> DeviceCatalogBinding {
        DeviceCatalogBinding {
            catalog: Sha256Digest::from_bytes([11; 32]),
            source: Sha256Digest::from_bytes([12; 32]),
        }
    }

    fn fixture() -> Result<(tempfile::TempDir, ConfigurationStore)> {
        let owner = tempfile::tempdir()?;
        let lease = Arc::new(ServiceLease::acquire(owner.path())?);
        let store = ConfigurationStore::open(
            lease,
            Sha256Digest::from_bytes([1; 32]),
            Incarnation::from_bytes([2; 16]),
        )?;
        Ok((owner, store))
    }
    fn enabled(store: &ConfigurationStore) -> Result<DeviceConfiguration> {
        let mut value = store.device(binding()).load()?;
        value.revision += 1;
        value.context.enabled = true;
        value.context.selected_model = Some(SelectedModel::Arbiter);
        value.context.indexes = vec![Enrollment {
            index_id: IndexId::from_identity(Incarnation::from_bytes([4; 16])),
            tasks: BTreeSet::from([Task::ContextAction]),
        }];
        Ok(value)
    }

    #[test]
    fn disabled_load_does_not_create_optional_state() -> Result<()> {
        let (owner, store) = fixture()?;
        assert!(!store.device(binding()).load()?.context.enabled && !store.device(binding()).load()?.focus.enabled);
        assert!(!owner.path().join(DIRECTORY).exists());
        Ok(())
    }
    #[test]
    fn retained_v2_requires_explicit_initialization_and_preserves_all_original_bytes() -> Result<()>
    {
        use sha2::{Digest, Sha256};
        let (owner, store) = fixture()?;
        let legacy = owner.path().join("arbiter-v2");
        std::fs::create_dir_all(legacy.join("assets/retained"))?;
        let bytes = include_bytes!("../../../../fixtures/arbiter/configuration-disabled-v2.json");
        std::fs::write(legacy.join(CONFIGURATION), bytes)?;
        std::fs::write(
            legacy.join("assets/retained/operation.json"),
            b"original unfinished custody",
        )?;
        assert!(store.device(binding()).load().is_err());
        assert!(!owner.path().join(DIRECTORY).exists());
        let digest = Sha256Digest::from_bytes(Sha256::digest(bytes).into());
        assert_eq!(store.legacy_configuration_digest()?, Some(digest));
        assert!(
            store.device(binding())
                .initialize_checked(Some(Sha256Digest::from_bytes([9; 32])), || Ok(()))
                .is_err()
        );
        assert!(!owner.path().join(DIRECTORY).exists());
        let current = store.device(binding()).initialize_checked(Some(digest), || Ok(()))?;
        assert_eq!(
            current,
            DeviceConfiguration::disabled(store.installation, store.catalog, binding())
        );
        assert!(!current.focus.enabled && !current.context.enabled);
        assert!(current.focus.indexes.is_empty() && current.context.indexes.is_empty());
        assert_eq!(std::fs::read(legacy.join(CONFIGURATION))?, bytes);
        assert_eq!(
            std::fs::read(legacy.join("assets/retained/operation.json"))?,
            b"original unfinished custody"
        );
        // The new device configuration is authoritative.
        assert_eq!(store.device(binding()).load()?, current);
        Ok(())
    }
    #[test]
    fn initialization_refuses_expired_authority_before_any_new_optional_state() -> Result<()> {
        let (owner, store) = fixture()?;
        assert!(
            store.device(binding())
                .initialize_checked(None, || anyhow::bail!(
                    "original management deadline expired"
                ))
                .is_err()
        );
        assert!(!owner.path().join(DIRECTORY).exists());
        assert_eq!(
            store.device(binding()).load()?,
            DeviceConfiguration::disabled(store.installation, store.catalog, binding())
        );
        Ok(())
    }
    #[test]
    fn legacy_state_cannot_be_bypassed_by_an_ordinary_configuration_cas() -> Result<()> {
        let (owner, store) = fixture()?;
        let candidate = enabled(&store)?;
        std::fs::create_dir(owner.path().join("arbiter-v2"))?;
        std::fs::write(owner.path().join("arbiter-v2/retained.bin"), b"must remain")?;
        assert!(store.device(binding()).apply_checked(1, &candidate, || Ok(())).is_err());
        assert!(!owner.path().join(DIRECTORY).exists());
        assert_eq!(
            std::fs::read(owner.path().join("arbiter-v2/retained.bin"))?,
            b"must remain"
        );
        Ok(())
    }
    #[test]
    fn partial_v3_directory_never_bypasses_explicit_legacy_initialization() -> Result<()> {
        use sha2::{Digest, Sha256};
        for interrupted_initialize in [false, true] {
            let (owner, store) = fixture()?;
            let candidate = enabled(&store)?;
            let bytes =
                include_bytes!("../../../../fixtures/arbiter/configuration-disabled-v2.json");
            let digest = Sha256Digest::from_bytes(Sha256::digest(bytes).into());
            let legacy = owner.path().join("arbiter-v2");
            std::fs::create_dir(&legacy)?;
            std::fs::write(legacy.join(CONFIGURATION), bytes)?;
            if interrupted_initialize {
                let checks = std::cell::Cell::new(0usize);
                assert!(
                    store.device(binding())
                        .initialize_checked(Some(digest), || {
                            checks.set(checks.get() + 1);
                            ensure!(
                                checks.get() < 2,
                                "original liveness ended after directory creation"
                            );
                            Ok(())
                        })
                        .is_err()
                );
                assert_eq!(checks.get(), 2);
            } else {
                std::fs::create_dir_all(owner.path().join(DIRECTORY).join("assets"))?;
                std::fs::write(owner.path().join(DIRECTORY).join("configuration.lock"), b"")?;
            }
            assert!(owner.path().join(DIRECTORY).is_dir());
            assert!(!owner.path().join(DIRECTORY).join(CONFIGURATION).exists());
            assert!(store.device(binding()).load().is_err());
            assert!(store.device(binding()).apply_checked(1, &candidate, || Ok(())).is_err());
            let entered = std::cell::Cell::new(false);
            assert!(
                store.device(binding())
                    .with_current(
                        || Ok(()),
                        |_| {
                            entered.set(true);
                            Ok(())
                        }
                    )
                    .is_err()
            );
            assert!(!entered.get());
            assert!(!owner.path().join(DIRECTORY).join(CONFIGURATION).exists());
            assert_eq!(std::fs::read(legacy.join(CONFIGURATION))?, bytes);
            let initialized = store.device(binding()).initialize_checked(Some(digest), || Ok(()))?;
            assert_eq!(
                initialized,
                DeviceConfiguration::disabled(store.installation, store.catalog, binding())
            );
            assert_eq!(store.device(binding()).load()?, initialized);
            assert_eq!(std::fs::read(legacy.join(CONFIGURATION))?, bytes);
        }
        Ok(())
    }
    #[test]
    fn independent_focus_consent_survives_reopen_without_enabling_context() -> Result<()> {
        let (_owner, store) = fixture()?;
        let mut selected = DeviceConfiguration::disabled(store.installation, store.catalog, binding());
        selected.revision = 2;
        selected.focus.enabled = true;
        selected.focus.selected_model = Some(SelectedModel::Focus);
        selected.focus.indexes = vec![Enrollment {
            index_id: IndexId::from_identity(Incarnation::from_bytes([4; 16])),
            tasks: BTreeSet::from([Task::FocusRank]),
        }];
        assert_eq!(store.device(binding()).apply_checked(1, &selected, || Ok(()))?, selected);
        assert_eq!(store.device(binding()).load()?, selected);
        assert!(!store.device(binding()).load()?.context.enabled);
        assert!(store.device(binding()).load()?.context.indexes.is_empty());
        Ok(())
    }
    #[test]
    fn explicit_enrollment_cas_survives_reopen_and_stale_write_refuses() -> Result<()> {
        let (_owner, store) = fixture()?;
        let selected = enabled(&store)?;
        assert_eq!(store.device(binding()).apply_checked(1, &selected, || Ok(()))?, selected);
        assert_eq!(store.device(binding()).load()?, selected);
        assert!(store.device(binding()).apply_checked(1, &selected, || Ok(())).is_err());
        assert_eq!(store.device(binding()).load()?, selected);
        let other = ConfigurationStore::open(
            store._ownership.clone(),
            store.installation,
            Incarnation::from_bytes([9; 16]),
        )?;
        assert!(other.device(binding()).load().is_err());
        Ok(())
    }
    #[test]
    fn interrupted_conflicting_staging_is_preserved_without_publishing() -> Result<()> {
        let (owner, store) = fixture()?;
        std::fs::create_dir(owner.path().join(DIRECTORY))?;
        let stage = owner.path().join(DIRECTORY).join("device-configuration-2.part");
        std::fs::write(&stage, b"conflicting interrupted state")?;
        assert!(store.device(binding()).apply_checked(1, &enabled(&store)?, || Ok(())).is_err());
        assert_eq!(std::fs::read(stage)?, b"conflicting interrupted state");
        assert!(!store.device(binding()).load()?.context.enabled && !store.device(binding()).load()?.focus.enabled);
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn redirected_state_directory_is_never_followed() -> Result<()> {
        let (owner, store) = fixture()?;
        let outside = tempfile::tempdir()?;
        std::os::unix::fs::symlink(outside.path(), owner.path().join(DIRECTORY))?;
        assert!(store.device(binding()).load().is_err());
        assert!(
            store.device(binding())
                .apply_checked(
                    1,
                    &DeviceConfiguration {
                        revision: 2,
                        ..DeviceConfiguration::disabled(store.installation, store.catalog, binding())
                    }, || Ok(()))
                .is_err()
        );
        assert!(std::fs::read_dir(outside.path())?.next().is_none());
        Ok(())
    }
    #[test]
    fn management_check_after_writer_wait_refuses_without_creating_optional_state() -> Result<()> {
        use std::sync::{
            Barrier,
            atomic::{AtomicBool, Ordering},
        };
        let (owner, store) = fixture()?;
        let store = Arc::new(store);
        let candidate = enabled(&store)?;
        let held = store.writer.lock().unwrap();
        let entered = Arc::new(Barrier::new(2));
        let live = Arc::new(AtomicBool::new(true));
        let child_store = store.clone();
        let child_entered = entered.clone();
        let child_live = live.clone();
        let task = std::thread::spawn(move || {
            child_entered.wait();
            child_store.device(binding()).apply_checked(1, &candidate, || {
                ensure!(
                    child_live.load(Ordering::Acquire),
                    "management request expired"
                );
                Ok(())
            })
        });
        entered.wait();
        live.store(false, Ordering::Release);
        drop(held);
        assert!(task.join().unwrap().is_err());
        assert!(!owner.path().join(DIRECTORY).exists());
        assert!(!store.device(binding()).load()?.context.enabled && !store.device(binding()).load()?.focus.enabled);
        Ok(())
    }
    #[test]
    fn final_delivery_policy_admission_refuses_busy_writer_without_waiting_or_effect() -> Result<()>
    {
        let (_root, store) = fixture()?;
        let current = enabled(&store)?;
        store.device(binding()).apply_checked(1, &current, || Ok(()))?;
        let _held = store.writer.lock().unwrap();
        let mut effect = false;
        assert!(
            store.device(binding())
                .with_current(
                    || Ok(()),
                    |_| {
                        effect = true;
                        Ok(())
                    }
                )
                .is_err()
        );
        assert!(!effect);
        Ok(())
    }
    #[test]
    fn final_delivery_shared_file_lock_fences_another_configuration_adapter() -> Result<()> {
        let (_root, store) = fixture()?;
        let current = enabled(&store)?;
        store.device(binding()).apply_checked(1, &current, || Ok(()))?;
        let other =
            ConfigurationStore::open(store._ownership.clone(), store.installation, store.catalog)?;
        let mut disabled = current.clone();
        disabled.revision += 1;
        disabled.context.enabled = false;
        store.device(binding()).with_current(||Ok(()),|observed| {
            assert_eq!(*observed,current);
            assert!(other.device(binding()).apply_checked(2,&disabled, || Ok(())).is_err(),"another adapter cannot publish while actual delivery poll owns shared policy lock");
            Ok(())
        })?;
        assert_eq!(other.device(binding()).apply_checked(2, &disabled, || Ok(()))?, disabled);
        assert_eq!(store.device(binding()).load()?, disabled);
        Ok(())
    }
}

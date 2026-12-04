// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::arbiter::{device::*, *};
fn binding() -> DeviceCatalogBinding {
    DeviceCatalogBinding {
        catalog: Sha256Digest::from_bytes([10; 32]),
        source: Sha256Digest::from_bytes([11; 32]),
    }
}
fn fixture() -> Result<(tempfile::TempDir, ConfigurationStore)> {
    let root = tempfile::tempdir()?;
    let lease = Arc::new(ServiceLease::acquire(root.path())?);
    let store = ConfigurationStore::open(
        lease,
        Sha256Digest::from_bytes([1; 32]),
        Incarnation::from_bytes([2; 16]),
    )?;
    Ok((root, store))
}
fn profile() -> Result<Profile> {
    let mut value: Profile = serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/arbiter/profile-downloads.json"
    ))?;
    value.stage = Some(Stage::Focus);
    value.model = ModelChoice::FocusQwenReranker06B;
    value.manifest = Sha256Digest::from_bytes([3; 32]);
    value.cpu_fit = Some(CpuFit::default());
    value.qualification = None;
    value.qualified_targets.clear();
    value.tasks = std::collections::BTreeSet::from([Task::FocusRank]);
    value.task_policies =
        std::collections::BTreeMap::from([(Task::FocusRank, Sha256Digest::from_bytes([9; 32]))]);
    value.abi = ScoreAbi {
        readout: Readout::FocusYesNo,
        inputs: ["input_ids", "attention_mask", "position_ids"]
            .into_iter()
            .map(|name| TensorContract {
                name: name.into(),
                element: TensorType::Int64,
                axes: vec!["batch".into(), "tokens".into()],
            })
            .collect(),
        output: TensorContract {
            name: "logits".into(),
            element: TensorType::Float32,
            axes: vec!["batch".into(), "labels".into()],
        },
    };
    value.max_tokens = 512;
    value.validate()?;
    Ok(value)
}
#[test]
fn absent_device_load_is_disabled_without_creating_state() -> Result<()> {
    let (root, store) = fixture()?;
    let value = store.device(binding()).load()?;
    assert!(!value.focus.enabled);
    assert_eq!(value.focus.device_policy, DevicePolicy::Auto);
    assert!(!root.path().join(DIRECTORY).exists());
    Ok(())
}
#[test]
fn current_cpu_preference_cas_and_catalog_source_binding_are_preserved() -> Result<()> {
    let (_root, store) = fixture()?;
    let initial = store
        .device(binding())
        .initialize_checked(None, || Ok(()))?;
    let mut candidate = initial.clone();
    candidate.revision += 1;
    candidate.context.device_policy = DevicePolicy::Cpu;
    candidate.context.gpu_precision = GpuPrecisionPreference::Fp16;
    assert_eq!(
        store
            .device(binding())
            .apply_checked(initial.revision, &candidate, || Ok(()))?,
        candidate
    );
    assert!(
        store
            .device(binding())
            .apply_checked(initial.revision, &candidate, || Ok(()))
            .is_err()
    );
    let mut wrong = binding();
    wrong.source = Sha256Digest::from_bytes([12; 32]);
    assert!(store.device(wrong).load().is_err());
    let observed = store
        .device(binding())
        .with_current(|| Ok(()), |current| Ok(current.clone()))?;
    assert_eq!(observed.context.device_policy, DevicePolicy::Cpu);
    assert_eq!(observed.context.gpu_precision, GpuPrecisionPreference::Fp16);
    Ok(())
}
#[test]
fn old_v2_initialization_remains_explicit_disabled_and_preserves_bytes() -> Result<()> {
    let (root, store) = fixture()?;
    let old = root.path().join("arbiter-v2");
    std::fs::create_dir(&old)?;
    let bytes = include_bytes!("../../../../../../fixtures/arbiter/configuration-disabled-v2.json");
    std::fs::write(old.join(CONFIGURATION), bytes)?;
    assert!(store.device(binding()).load().is_err());
    assert!(
        store
            .device(binding())
            .initialize_checked(None, || Ok(()))
            .is_err()
    );
    let current = store
        .device(binding())
        .initialize_checked(Some(digest(bytes)), || Ok(()))?;
    assert!(!current.focus.enabled && !current.context.enabled);
    assert_eq!(std::fs::read(old.join(CONFIGURATION))?, bytes);
    Ok(())
}

#[test]
fn recovered_current_configuration_stage_requires_fsync_and_preserves_custody() -> Result<()> {
    use std::cell::Cell;
    let (root, store) = fixture()?;
    let device = store.device(binding());
    let original = device.initialize_checked(None, || Ok(()))?;
    let raw = original.canonical_bytes()?;
    let mut candidate = original.clone();
    candidate.revision += 1;
    candidate.focus.device_policy = DevicePolicy::Cpu;
    let directory = store.root.open_dir(OsStr::new(DIRECTORY))?;
    let prior = directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read)?;
    let stage_name = format!("device-configuration-{}.part", candidate.revision);
    let calls = Cell::new(0u64);
    let fail_sync = |_: &File| -> Result<()> {
        calls.set(calls.get() + 1);
        anyhow::bail!("injected stage fsync failure")
    };
    let staged_identity = {
        assert!(
            device
                .publish_synced(&directory, &candidate, Some(&prior), &|| Ok(()), &fail_sync)
                .is_err()
        );
        assert_eq!(calls.get(), 1);
        let stage = directory.open_file(OsStr::new(&stage_name), SetupFileMode::Read)?;
        assert_eq!(bounded(&stage)?, candidate.canonical_bytes()?);
        crate::store_fs::file_identity(&stage)?
    };
    assert!(
        device
            .publish_synced(&directory, &candidate, Some(&prior), &|| Ok(()), &fail_sync)
            .is_err()
    );
    assert_eq!(calls.get(), 2, "reopening a complete stage must retry fsync");
    assert_eq!(std::fs::read(root.path().join(DIRECTORY).join(CONFIGURATION))?, raw);
    let stage = directory.open_file(OsStr::new(&stage_name), SetupFileMode::Read)?;
    assert_eq!(crate::store_fs::file_identity(&stage)?, staged_identity);
    drop(stage);
    assert_eq!(
        device.publish(&directory, &candidate, Some(&prior), &|| Ok(()))?,
        candidate
    );
    let published = directory.open_file(OsStr::new(CONFIGURATION), SetupFileMode::Read)?;
    assert_eq!(crate::store_fs::file_identity(&published)?, staged_identity);
    Ok(())
}

fn catalog_profiles() -> Result<Vec<Profile>> {
    let focus = profile()?;
    let mut compact = focus.clone();
    compact.model = ModelChoice::ContextQwenCompact;
    compact.stage = Some(Stage::Context);
    compact.manifest = Sha256Digest::from_bytes([4; 32]);
    compact.tasks = std::collections::BTreeSet::from([Task::ContextAction]);
    compact.task_policies = std::collections::BTreeMap::from([(
        Task::ContextAction,
        Sha256Digest::from_bytes([9; 32]),
    )]);
    compact.abi = ScoreAbi {
        readout: Readout::DecisionSymbol,
        inputs: vec![
            TensorContract {
                name: "input_ids".into(),
                element: TensorType::Int64,
                axes: vec!["batch_1".into(), "tokens".into()],
            },
            TensorContract {
                name: "attention_mask".into(),
                element: TensorType::Int64,
                axes: vec!["batch_1".into(), "tokens".into()],
            },
            TensorContract {
                name: "position_ids".into(),
                element: TensorType::Int64,
                axes: vec!["batch_1".into(), "tokens".into()],
            },
            TensorContract {
                name: "decision_positions".into(),
                element: TensorType::Int64,
                axes: vec!["batch_1".into()],
            },
            TensorContract {
                name: "candidate_positions".into(),
                element: TensorType::Int64,
                axes: vec!["batch_1".into(), "options".into()],
            },
            TensorContract {
                name: "option_mask".into(),
                element: TensorType::Bool,
                axes: vec!["batch_1".into(), "options".into()],
            },
        ],
        output: TensorContract {
            name: "scores".into(),
            element: TensorType::Float32,
            axes: vec!["batch_1".into(), "options".into()],
        },
    };
    for value in [&focus, &compact] {
        value.validate()?;
    }
    Ok(vec![focus, compact])
}
fn catalog(profiles: &[Profile]) -> Result<DeviceCatalog> {
    use airk_core::arbiter::device::*;
    let row = |i: usize| -> Result<VariantReference> {
        Ok(VariantReference {
            manifest: profiles[i].manifest,
            execution_identity: profiles[i].device_execution_identity()?,
        })
    };
    Ok(DeviceCatalog {
        schema: DEVICE_CATALOG_SCHEMA.into(),
        focus: vec![row(0)?],
        arbiter: vec![row(1)?],
    })
}
#[test]
fn native_four_to_four_rebind_preserves_settings_and_rejects_unknown_or_stale_authority()
-> Result<()> {
    let (root, store) = fixture()?;
    let profiles = catalog_profiles()?;
    let old_catalog = catalog(&profiles)?;
    let new_catalog = old_catalog.clone();
    let resolve = |pin| profiles.iter().find(|profile| profile.manifest == pin);
    let old_binding = old_catalog.binding(Sha256Digest::from_bytes([40; 32]), resolve)?;
    let new_binding = new_catalog.binding(Sha256Digest::from_bytes([41; 32]), resolve)?;
    let original = store
        .device(old_binding.clone())
        .initialize_checked(None, || Ok(()))?;
    let mut settings = original.clone();
    settings.revision += 1;
    settings.focus.enabled = true;
    settings.focus.selected_model = Some(SelectedModel::Focus);
    settings.focus.device_policy = DevicePolicy::Cpu;
    settings.focus.gpu_precision = GpuPrecisionPreference::Fp16;
    settings.focus.indexes = vec![Enrollment {
        index_id: airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes(
            [4; 16],
        )),
        tasks: std::collections::BTreeSet::from([Task::FocusRank]),
    }];
    store
        .device(old_binding.clone())
        .apply_checked(original.revision, &settings, || Ok(()))?;
    let raw = settings.canonical_bytes()?;
    let observed = store
        .device(new_binding.clone())
        .inspect_device_binding()?
        .unwrap();
    assert_eq!(observed.binding, old_binding);
    assert_eq!(observed.configuration_sha256, digest(&raw));
    assert!(store.device(new_binding.clone()).load().is_err()); // strict ordinary decoding is not relaxed
    let authorize = |old: &DeviceCatalogBinding, new: &DeviceCatalogBinding| -> Result<()> {
        ensure!(
            old == &old_binding && new == &new_binding,
            "native compiled transition owner mismatch"
        );
        Ok(())
    };
    let denied = |_: &DeviceCatalogBinding, _: &DeviceCatalogBinding| -> Result<()> {
        anyhow::bail!("native transition revoked")
    };
    assert!(
        store
            .device(new_binding.clone())
            .rebind_checked(
                CatalogRebindRequest {
                    expected_revision: settings.revision,
                    expected_configuration: digest(&raw),
                    expected_old: &old_binding,
                    old_catalog: &old_catalog,
                    new_catalog: &new_catalog,
                    resolve_old: &resolve,
                    resolve_new: &resolve,
                    authorize: &denied
                },
                || Ok(())
            )
            .is_err()
    );
    assert!(
        store
            .device(new_binding.clone())
            .rebind_checked(
                CatalogRebindRequest {
                    expected_revision: settings.revision,
                    expected_configuration: Sha256Digest::from_bytes([99; 32]),
                    expected_old: &old_binding,
                    old_catalog: &old_catalog,
                    new_catalog: &new_catalog,
                    resolve_old: &resolve,
                    resolve_new: &resolve,
                    authorize: &authorize
                },
                || Ok(())
            )
            .is_err()
    );
    assert_eq!(
        std::fs::read(root.path().join(DIRECTORY).join(CONFIGURATION))?,
        raw
    );
    let request = || CatalogRebindRequest {
        expected_revision: settings.revision,
        expected_configuration: digest(&raw),
        expected_old: &old_binding,
        old_catalog: &old_catalog,
        new_catalog: &new_catalog,
        resolve_old: &resolve,
        resolve_new: &resolve,
        authorize: &authorize,
    };
    let current = store
        .device(new_binding.clone())
        .rebind_checked(request(), || Ok(()))?;
    assert_eq!(current.focus, settings.focus);
    assert_eq!(current.context, settings.context);
    assert_eq!(current.revision, settings.revision + 1);
    assert_eq!(current.device_catalog, new_binding);
    assert_eq!(current.catalog, settings.catalog);
    assert_eq!(current.installation, settings.installation);
    assert_eq!(
        std::fs::read(
            root.path()
                .join(DIRECTORY)
                .join(format!("configuration-v4-{}.retained", digest(&raw)))
        )?,
        raw
    );
    assert!(store.device(old_binding.clone()).load().is_err());
    assert!(
        store
            .device(new_binding.clone())
            .rebind_checked(request(), || Ok(()))
            .is_err()
    );
    let reloaded = store.device(new_binding).load()?;
    assert_eq!(reloaded, current);
    Ok(())
}

#[test]
fn already_initialized_device_read_rechecks_liveness_before_success() -> Result<()> {
    use std::cell::Cell;
    let (root, store) = fixture()?;
    store
        .device(binding())
        .initialize_checked(None, || Ok(()))?;
    let before = std::fs::read(root.path().join(DIRECTORY).join(CONFIGURATION))?;
    let checks = Cell::new(0u32);
    let revoke = || {
        checks.set(checks.get() + 1);
        if checks.get() == 2 {
            anyhow::bail!("original authority revoked after existing configuration read");
        }
        Ok(())
    };
    assert!(
        store
            .device(binding())
            .initialize_checked(None, revoke)
            .is_err()
    );
    assert_eq!(checks.get(), 2);
    assert_eq!(
        std::fs::read(root.path().join(DIRECTORY).join(CONFIGURATION))?,
        before
    );
    Ok(())
}

#[test]
fn initialization_observation_requires_actual_absence_and_never_hides_current_corruption()
-> Result<()> {
    let (root, store) = fixture()?;
    assert!(
        store
            .device(binding())
            .initialization_status(|| Ok(()))?
            .is_none()
    );
    let legacy = root.path().join("arbiter-v2");
    std::fs::create_dir(&legacy)?;
    let bytes = include_bytes!("../../../../../../fixtures/arbiter/configuration-disabled-v2.json");
    std::fs::write(legacy.join(CONFIGURATION), bytes)?;
    let observed = store
        .device(binding())
        .initialization_status(|| Ok(()))?
        .unwrap();
    assert_eq!(observed.actual_legacy_digest, Some(digest(bytes)));
    let current = root.path().join(DIRECTORY);
    std::fs::create_dir(&current)?;
    std::fs::write(
        current.join(CONFIGURATION),
        b"corrupt current configuration3",
    )?;
    assert!(
        store
            .device(binding())
            .initialization_status(|| Ok(()))?
            .is_none()
    );
    assert!(store.device(binding()).load().is_err());
    assert_eq!(
        std::fs::read(current.join(CONFIGURATION))?,
        b"corrupt current configuration3"
    );
    Ok(())
}
#[test]
fn ambiguous_legacy_or_revoked_initialization_observation_refuses() -> Result<()> {
    let (root, store) = fixture()?;
    for name in ["arbiter-v1", "arbiter-v2"] {
        let directory = root.path().join(name);
        std::fs::create_dir(&directory)?;
        std::fs::write(directory.join(CONFIGURATION), b"original retained bytes")?;
    }
    assert!(
        store
            .device(binding())
            .initialization_status(|| Ok(()))
            .is_err()
    );
    assert!(
        store
            .device(binding())
            .initialization_status(|| anyhow::bail!("original observation authority revoked"))
            .is_err()
    );
    assert!(!root.path().join(DIRECTORY).exists());
    Ok(())
}

#[test]
fn obsolete_configuration_schemas_are_refused_without_publication_or_archiving() -> Result<()> {
    for schema in ["airk.arbiter.configuration/3", "airk.arbiter.configuration/4"] {
        let (root, store) = fixture()?;
        let directory = root.path().join(DIRECTORY);
        let device = store.device(binding());
        let current = device.initialize_checked(None, || Ok(()))?;
        assert_eq!(device.load()?, current);
        assert!(device.inspect_device_binding()?.is_some());
        let configuration = directory.join(CONFIGURATION);
        let raw = if schema.ends_with("/3") {
            Configuration::disabled(current.installation, current.catalog).canonical_bytes()?
        } else {
            let mut obsolete = serde_json::to_value(&current)?;
            obsolete["schema"] = schema.into();
            serde_json::to_vec(&obsolete)?
        };
        std::fs::write(&configuration, &raw)?;

        let error = "unknown Arbiter configuration schema; original bytes preserved";
        assert_eq!(device.load().unwrap_err().to_string(), error);
        assert_eq!(device.inspect_device_binding().unwrap_err().to_string(), error);
        assert_eq!(device.initialize_checked(None, || Ok(())).unwrap_err().to_string(), error);
        let mut proposed = current;
        proposed.revision += 1;
        assert_eq!(
            device.apply_checked(1, &proposed, || Ok(())).unwrap_err().to_string(),
            error
        );
        assert_eq!(
            device.with_current::<()>(|| Ok(()), |_| panic!("obsolete state reached delivery"))
                .unwrap_err().to_string(),
            error
        );
        assert_eq!(std::fs::read(configuration)?, raw);
        assert!(
            std::fs::read_dir(&directory)?
                .collect::<std::io::Result<Vec<_>>>()?
                .iter()
                .all(|entry| !entry.file_name().to_string_lossy().ends_with(".retained"))
        );
    }
    Ok(())
}

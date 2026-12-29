// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::collections::BTreeMap;

const ORIGINAL: Incarnation = Incarnation::from_bytes([21; 16]);
const FRESH: Incarnation = Incarnation::from_bytes([22; 16]);
const RESTART: Incarnation = Incarnation::from_bytes([23; 16]);

struct Sample {
    _temp: tempfile::TempDir,
    collection: Collection,
    preferences: RecoveryPreferences,
    checksum: Sha256Digest,
}

impl Sample {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let data = temp.path().join("data");
        fs::create_dir_all(&source)?;
        fs::create_dir_all(&data)?;
        let source = source.canonicalize()?;
        let data = data.canonicalize()?;
        let root = source.to_str().unwrap();
        let collection = Collection::initialize(&data, root, "fixture", ORIGINAL)?;
        let store = collection.selected_store()?;
        let preferences = RecoveryPreferences {
            roots: Some(crate::roots::RootConfig::initial_setup_bytes(
                &source,
                &data,
                &BTreeMap::new(),
            )?),
            scan_limits: None,
            generated_files: Some(GeneratedFilesDefault::ON),
        };
        {
            let _writer = store.lock()?;
            for (name, bytes) in preferences.encode(&collection)? {
                fs::write(store.directory().join(name), bytes)?;
            }
        }
        let checksum = crate::service::collection::settings_digest(&store, root)?;
        Ok(Self {
            _temp: temp,
            collection,
            preferences,
            checksum,
        })
    }

    fn active(&self) -> PathBuf {
        self.collection.directory.join("active.json")
    }

    fn repair(&self, registry: bool) -> Result<bool> {
        self.collection.repair_damaged_selection(
            FRESH,
            ORIGINAL,
            self.checksum,
            self.preferences.roots.as_deref(),
            || {
                Ok(registry.then(|| RecoveryPreferences {
                    roots: self.preferences.roots.clone(),
                    scan_limits: self.preferences.scan_limits.clone(),
                    generated_files: self.preferences.generated_files,
                }))
            },
        )
    }

    fn assert_selection(&self, slot: Incarnation) -> Result<()> {
        assert_eq!(self.collection.manifest()?.active, slot);
        let store = self.collection.selected_store()?;
        assert_eq!(
            settings_id(&captured_preferences(&store, &self.collection.owner.root)?),
            self.checksum
        );
        assert!(
            !store
                .directory()
                .join(crate::index::DATABASE_FILE)
                .try_exists()?
        );
        Ok(())
    }
}

#[test]
fn g12_repairs_only_proved_selection_damage_with_matching_settings() -> Result<()> {
    for damage in [
        "missing manifest",
        "empty manifest",
        "truncated manifest",
        "missing slot",
    ] {
        let s = Sample::new()?;
        let before = fs::read(s.active())?;
        let healthy = s.collection.selected_store()?;
        assert!(!s.repair(true)?);
        assert_eq!(fs::read(s.active())?, before);
        assert_eq!(
            settings_id(&captured_preferences(&healthy, &s.collection.owner.root)?),
            s.checksum
        );
        let expected = match damage {
            "missing manifest" => {
                fs::remove_file(s.active())?;
                SelectionDamage::ManifestMissing
            }
            "empty manifest" => {
                fs::write(s.active(), [])?;
                SelectionDamage::ManifestMalformed
            }
            "truncated manifest" => {
                fs::write(s.active(), &before[..before.len() / 2])?;
                SelectionDamage::ManifestMalformed
            }
            "missing slot" => {
                let old_slot = s.collection.slot(ORIGINAL);
                for (name, _) in s.preferences.encode(&s.collection)? {
                    fs::remove_file(old_slot.join(name))?;
                }
                fs::remove_dir(&old_slot)?;
                SelectionDamage::SelectedSlotMissing
            }
            _ => unreachable!(),
        };
        let error = s
            .collection
            .select()
            .err()
            .context("damaged selection opened")?;
        assert_eq!(
            error.downcast_ref::<SelectionDamage>(),
            Some(&expected),
            "{damage}"
        );
        assert!(s.repair(damage == "missing slot")?, "{damage}");
        s.assert_selection(FRESH)?;
        assert_eq!(
            s.collection.slot(ORIGINAL).exists(),
            damage != "missing slot"
        );
    }
    Ok(())
}

#[test]
fn g12_only_the_inspected_slot_or_verified_registry_preferences_can_supply_settings() -> Result<()>
{
    let s = Sample::new()?;
    let intended = s.collection.slot(ORIGINAL);
    let stranger = s.collection.slot(RESTART);
    fs::create_dir(&stranger)?;
    for (name, bytes) in s.preferences.encode(&s.collection)? {
        fs::write(stranger.join(name), bytes)?;
        fs::remove_file(intended.join(name))?;
    }
    fs::remove_dir(&intended)?;
    let before = fs::read(s.active())?;
    let error = s.repair(false).unwrap_err();
    assert!(error.is::<SelectionSettingsUnverified>(), "{error:#}");
    let bogus = RecoveryPreferences {
        roots: None,
        scan_limits: None,
        generated_files: None,
    };
    let error = s
        .collection
        .repair_damaged_selection(FRESH, ORIGINAL, s.checksum, None, || Ok(Some(bogus)))
        .unwrap_err();
    assert!(error.is::<SelectionSettingsUnverified>(), "{error:#}");
    assert_eq!(fs::read(s.active())?, before);
    assert!(!s.collection.slot(FRESH).exists());
    assert!(s.repair(true)?);
    assert!(stranger.is_dir());
    Ok(())
}

#[test]
fn g12_provisional_selection_keeps_existing_retirement_records_and_old_slots() -> Result<()> {
    let s = Sample::new()?;
    fs::create_dir(s.collection.slot(RESTART))?;
    let mut record = s.collection.manifest()?;
    record.retired.push(Retired {
        slot: RESTART,
        incarnation: None,
    });
    write(&s.collection, "active.json", &record)?;
    let old_slot = s.collection.slot(ORIGINAL);
    for (name, _) in s.preferences.encode(&s.collection)? {
        fs::remove_file(old_slot.join(name))?;
    }
    fs::remove_dir(old_slot)?;
    assert!(s.repair(true)?);
    assert_eq!(s.collection.manifest()?.retired[0].slot, RESTART);
    // Ordinary retirement may finish records condemned before the damage.
    assert_eq!(s.collection.retire()?.removed_directories, 1);
    assert!(!s.collection.slot(RESTART).is_dir());
    s.assert_selection(FRESH)?;
    Ok(())
}

#[test]
fn g12_repair_refuses_another_jobs_receipt_or_a_retired_target() -> Result<()> {
    for wrong_job in [true, false] {
        let s = Sample::new()?;
        let target = if wrong_job { RESTART } else { FRESH };
        let copy = s.collection.slot(target);
        fs::create_dir(&copy)?;
        for (name, bytes) in s.preferences.encode(&s.collection)? {
            fs::write(copy.join(name), bytes)?;
        }
        write(
            &s.collection,
            "initial-slot.json",
            &Initial {
                version: 140,
                owner: s.collection.binding,
                slot: target,
            },
        )?;
        if wrong_job {
            fs::remove_file(s.active())?;
        } else {
            let mut record = s.collection.manifest()?;
            record.retired.push(Retired {
                slot: target,
                incarnation: Some(target),
            });
            write(&s.collection, "active.json", &record)?;
            fs::rename(s.collection.slot(ORIGINAL), s._temp.path().join("offline"))?;
        }
        let manifest_before = fs::read(s.active()).ok();
        let error = s
            .repair(true)
            .err()
            .context("an ineligible receipt or copy was used")?;
        let reason = if wrong_job {
            "foreign initial slot receipt"
        } else {
            "repair slot is already retired"
        };
        assert!(format!("{error:#}").contains(reason), "{error:#}");
        assert_eq!(fs::read(s.active()).ok(), manifest_before);
        assert!(copy.join("roots.json").is_file());
    }
    Ok(())
}

#[test]
fn g12_repair_resumes_on_either_side_of_the_selection_write() -> Result<()> {
    for failure in [
        RepairStage::SlotCreated,
        RepairStage::PreferenceWritten("roots.json"),
        RepairStage::PreferenceWritten(GeneratedFilesDefault::FILE),
        RepairStage::SlotReady,
        RepairStage::SelectionWritten,
    ] {
        let s = Sample::new()?;
        fs::remove_file(s.active())?;
        let error = s
            .collection
            .repair_selection_observed(
                FRESH,
                ORIGINAL,
                s.checksum,
                None,
                || Ok(None),
                |stage| {
                    if stage == failure && stage == RepairStage::PreferenceWritten("roots.json") {
                        return Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into());
                    }
                    ensure!(stage != failure, "interrupted at selection boundary");
                    Ok(())
                },
            )
            .unwrap_err();
        if failure == RepairStage::PreferenceWritten("roots.json") {
            assert_eq!(
                crate::capacity::storage_pressure_code(&error),
                Some("filesystem_storage_full")
            );
        } else {
            assert!(error.to_string().contains("interrupted"));
        }
        assert_eq!(
            s.collection.directory.join("initial-slot.json").exists(),
            matches!(
                failure,
                RepairStage::SlotReady | RepairStage::SelectionWritten
            )
        );
        let repaired = s.repair(false)?;
        assert_eq!(repaired, failure != RepairStage::SelectionWritten);
        let reopened = Collection::initialize(
            Path::new(&s.collection.owner.data_root),
            &s.collection.owner.root,
            &s.collection.owner.collection,
            RESTART,
        )?;
        assert!(!reopened.directory.join("initial-slot.json").exists());
        s.assert_selection(FRESH)?;
        assert!(s.collection.slot(ORIGINAL).is_dir());
        assert!(!s.collection.slot(RESTART).exists());
    }
    Ok(())
}

#[test]
fn g12_repair_does_not_adopt_a_new_format_link_foreign_owner_or_lock() -> Result<()> {
    let locked = Sample::new()?;
    let store = locked.collection.selected_store()?;
    let writer = store.lock()?;
    fs::write(locked.active(), b"{")?;
    assert!(locked.repair(true).is_err());
    assert!(!locked.collection.slot(FRESH).exists());
    drop(writer);

    for refusal in ["future", "foreign", "link"] {
        let s = Sample::new()?;
        match refusal {
            "future" => {
                let mut record = s.collection.manifest()?;
                record.version += 1;
                write(&s.collection, "active.json", &record)?;
            }
            "foreign" => {
                let mut owner = s.collection.owner.clone();
                owner.root.push_str("-other");
                write(&s.collection, "service-owner.json", &owner)?;
            }
            "link" => {
                let other = s.collection.directory.join("other.json");
                fs::rename(s.active(), &other)?;
                fs::hard_link(other, s.active())?;
            }
            _ => unreachable!(),
        }
        let original = fs::read(s.active())?;
        let error = s.repair(true).unwrap_err();
        assert!(!error.is::<SelectionDamage>(), "{error:#}");
        assert_eq!(fs::read(s.active())?, original);
        assert!(!s.collection.slot(FRESH).exists());
    }
    Ok(())
}

#[test]
fn g12_ignores_non_slot_names_on_initialization_and_repair() -> Result<()> {
    let s = Sample::new()?;
    let parent = s.collection.directory.join("incarnations");
    let extra = parent.join(".DS_Store");
    fs::write(&extra, b"keep me")?;
    fs::remove_file(s.active())?;
    assert!(s.repair(true)?);
    s.assert_selection(FRESH)?;
    fs::remove_dir_all(s.collection.slot(ORIGINAL))?;
    fs::remove_dir_all(s.collection.slot(FRESH))?;
    fs::remove_file(s.active())?;
    let fresh = Collection::initialize(
        Path::new(&s.collection.owner.data_root),
        &s.collection.owner.root,
        &s.collection.owner.collection,
        RESTART,
    )?;
    assert_eq!(fresh.manifest()?.active, RESTART);
    assert_eq!(fs::read(extra)?, b"keep me");
    Ok(())
}

#[test]
fn g12_repair_resumes_partial_preferences_but_preserves_unproved_copies() -> Result<()> {
    for foreign in [false, true] {
        let s = Sample::new()?;
        fs::remove_file(s.active())?;
        let stage = s.collection.slot(FRESH);
        fs::create_dir(&stage)?;
        let roots = s.preferences.roots.as_ref().unwrap();
        let content = if foreign {
            b"foreign".as_slice()
        } else {
            &roots[..roots.len() / 2]
        };
        fs::write(stage.join("roots.json"), content)?;
        if foreign {
            assert!(
                s.repair(false)
                    .unwrap_err()
                    .is::<SelectionSettingsUnverified>()
            );
            assert!(!s.active().exists());
            assert_eq!(fs::read(stage.join("roots.json"))?, content);
        } else {
            assert!(s.repair(false)?);
            s.assert_selection(FRESH)?;
        }
    }
    Ok(())
}

#[test]
fn g12_repair_refuses_a_foreign_receipt_or_a_different_selected_copy() -> Result<()> {
    for foreign_receipt in [true, false] {
        let s = Sample::new()?;
        let receipt = s.collection.directory.join("initial-slot.json");
        let before = if foreign_receipt {
            write(
                &s.collection,
                "initial-slot.json",
                &Initial {
                    version: 140,
                    owner: Sha256Digest::from_bytes([99; 32]),
                    slot: FRESH,
                },
            )?;
            fs::remove_file(s.active())?;
            Some(fs::read(&receipt)?)
        } else {
            let mut manifest = s.collection.manifest()?;
            manifest.active = RESTART;
            write(&s.collection, "active.json", &manifest)?;
            Some(fs::read(s.active())?)
        };
        let error = s.repair(true).unwrap_err();
        if foreign_receipt {
            assert!(error.to_string().contains("foreign initial slot receipt"));
            assert_eq!(fs::read(receipt).ok(), before);
            assert!(!s.active().exists());
        } else {
            assert!(error.is::<SelectionSettingsUnverified>());
            assert_eq!(fs::read(s.active()).ok(), before);
        }
        assert!(!s.collection.slot(FRESH).exists());
        assert!(s.collection.slot(ORIGINAL).exists());
    }
    Ok(())
}

#[test]
fn g12_damage_witness_needs_only_a_shared_lock_and_marks_exclusive_contention() -> Result<()> {
    let s = Sample::new()?;
    fs::write(s.active(), b"{")?;
    let reader = shared_manifest_lock(&s.collection.directory)?;
    assert!(s.collection.selection_damage_witness(None)?.is_some());
    drop(reader);
    let writer = manifest_lock(&s.collection.directory)?;
    let error = s.collection.selection_damage_witness(None).unwrap_err();
    assert!(error.is::<SelectionContention>(), "{error:#}");
    drop(writer);
    let damage = s.collection.manifest().err().context("expected damage")?;
    let text = format!("{damage:#}");
    assert_eq!(
        text.matches(&SelectionDamage::ManifestMalformed.to_string())
            .count(),
        1
    );
    assert!(s.repair(true)?);
    Ok(())
}

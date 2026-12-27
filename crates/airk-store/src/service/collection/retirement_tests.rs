// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::collections::BTreeMap;

struct Fixture {
    _owner: tempfile::TempDir,
    collection: Collection,
    sibling: Collection,
    sibling_bytes: BTreeMap<PathBuf, Vec<u8>>,
}

fn slot(n: u8) -> Incarnation {
    Incarnation::from_bytes([n; 16])
}

fn content(directory: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            files.extend(content(&path)?);
        } else {
            files.insert(path.clone(), fs::read(path)?);
        }
    }
    Ok(files)
}

impl Fixture {
    fn new() -> Result<Self> {
        let owner = tempfile::tempdir()?;
        let data = owner.path().join("data");
        let source = owner.path().join("source");
        let sibling_source = owner.path().join("other");
        for path in [&data, &source, &sibling_source] {
            fs::create_dir(path)?;
        }
        let source = source.canonicalize()?;
        let sibling_source = sibling_source.canonicalize()?;
        let collection = Collection::initialize(&data, source.to_str().unwrap(), "main", slot(1))?;
        let sibling =
            Collection::initialize(&data, sibling_source.to_str().unwrap(), "healthy", slot(31))?;
        for collection in [&collection, &sibling] {
            let selected = collection.selected_store()?;
            tests::initialize(
                &selected,
                &collection.owner.root,
                collection.manifest()?.active,
            )?;
        }
        let sibling_bytes = content(&sibling.directory)?;
        Ok(Self {
            _owner: owner,
            collection,
            sibling,
            sibling_bytes,
        })
    }

    fn add_unlisted(&self, id: u8) -> Result<PathBuf> {
        let path = self.collection.slot(slot(id));
        fs::create_dir(&path)?;
        let store = self.collection.context_store(path.clone())?;
        tests::initialize(&store, &self.collection.owner.root, slot(id))?;
        Ok(path)
    }

    fn rebuild(&self, next: u8) -> Result<()> {
        let collection = &self.collection;
        let root = &collection.owner.root;
        let settings = settings_digest(&collection.selected_store()?, root)?;
        let mut replacement =
            collection.begin_replacement(slot(next), Sha256Digest::from_bytes([next; 32]))?;
        tests::initialize(&replacement.store(), root, slot(next))?;
        replacement.commit(None, settings)?;
        Ok(())
    }

    fn healthy_unchanged(&self) -> Result<()> {
        ensure!(
            content(&self.sibling.directory)? == self.sibling_bytes,
            "the healthy sibling changed"
        );
        Ok(())
    }
}

#[test]
fn blocked_retired_copy_allows_twelve_more_rebuilds_and_other_retirement() -> Result<()> {
    for unlisted in [false, true] {
        let fixture = Fixture::new()?;
        let copy = if unlisted {
            fixture.add_unlisted(40)?
        } else {
            fixture.collection.slot(slot(1))
        };
        let unknown = copy.join(".DS_Store");
        fs::write(&unknown, b"leave this alone")?;
        for next in 2..=13 {
            let old = fixture.collection.manifest()?.active;
            fixture.rebuild(next)?;
            fixture.collection.retire()?;
            if old != slot(1) || unlisted {
                assert!(
                    !fixture.collection.slot(old).exists(),
                    "earlier blocked copy held up {old}"
                );
            }
            assert_eq!(fs::read(&unknown)?, b"leave this alone");
            fixture.healthy_unchanged()?;
        }
        assert!(
            !fixture
                .collection
                .manifest()?
                .retired
                .iter()
                .any(|entry| entry.slot == slot(40))
        );
    }
    Ok(())
}

#[test]
fn listed_copies_with_damaged_databases_are_retired_after_twelve_rebuilds() -> Result<()> {
    let fixture = Fixture::new()?;
    for next in 2..=13 {
        let old = fixture.collection.manifest()?.active;
        let path = fixture.collection.slot(old);
        let database = path.join(crate::index::DATABASE_FILE);
        match next % 3 {
            0 => fs::write(&database, b"broken index data")?,
            1 => fs::write(&database, [])?,
            _ => fs::remove_file(&database)?,
        }
        fixture.rebuild(next)?;
        fixture.collection.retire()?;
        assert!(!path.exists(), "retired database left {path:?}");
        fixture.healthy_unchanged()?;
    }
    Ok(())
}

#[test]
fn a_held_reader_between_two_retirements_does_not_stop_either_free_copy() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let held = fixture.collection.select()?;
    fixture.rebuild(3)?;
    fixture.rebuild(4)?;
    fixture.collection.retire()?;
    fixture.collection.retire()?;
    assert!(!fixture.collection.slot(slot(1)).exists());
    assert!(fixture.collection.slot(slot(2)).exists());
    assert!(!fixture.collection.slot(slot(3)).exists());
    drop(held);
    fixture.collection.retire()?;
    assert!(!fixture.collection.slot(slot(2)).exists());
    fixture.healthy_unchanged()
}

#[test]
fn nine_unlisted_copies_and_a_reader_leave_room_for_another_rebuild() -> Result<()> {
    let fixture = Fixture::new()?;
    let held = fixture.collection.select()?;
    for id in 40..=48 {
        fixture.add_unlisted(id)?;
    }
    fixture.rebuild(2)?;
    fixture.collection.retire()?;
    assert!(fixture.collection.manifest()?.retired.len() < MAX_RETIRED);
    fixture.rebuild(3)?;
    assert!(held.store.directory().is_dir());
    drop(held);
    for _ in 0..=12 {
        fixture.collection.retire()?;
    }
    assert!((40..=48).all(|id| !fixture.collection.slot(slot(id)).exists()));
    fixture.healthy_unchanged()
}

#[test]
fn unlisted_copies_wait_for_success_after_a_missing_selection_preserves_retirements() -> Result<()>
{
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let unlisted = fixture.add_unlisted(40)?;
    let collection = &fixture.collection;
    let selected = collection.selected_store()?;
    let settings = settings_digest(&selected, &collection.owner.root)?;
    drop(selected);
    fs::rename(
        collection.slot(slot(2)),
        fixture._owner.path().join("offline-copy"),
    )?;
    assert!(
        collection.repair_damaged_selection(slot(3), slot(2), settings, None, || {
            Ok(Some(RecoveryPreferences {
                roots: None,
                scan_limits: None,
                generated_files: None,
            }))
        })?
    );
    assert_eq!(collection.manifest()?.retired[0].slot, slot(1));
    assert_eq!(collection.retire()?.removed_directories, 1);
    assert!(collection.manifest()?.retired.is_empty());
    assert!(unlisted.is_dir());
    fixture.rebuild(4)?;
    collection.retire()?;
    collection.retire()?;
    assert!(!unlisted.try_exists()?);
    fixture.healthy_unchanged()
}

#[test]
fn unlisted_copies_need_matching_readable_identity() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let mismatched = fixture.collection.slot(slot(41));
    fs::rename(fixture.add_unlisted(40)?, &mismatched)?;
    let unreadable = fixture.add_unlisted(42)?;
    fs::write(
        unreadable.join(crate::index::DATABASE_FILE),
        b"unreadable old copy",
    )?;
    let problem_copies = [&mismatched, &unreadable];
    let before = problem_copies
        .iter()
        .map(|path| content(path))
        .collect::<Result<Vec<_>>>()?;
    let report = fixture.collection.retire()?;
    assert_eq!(report.removed_directories, 1);
    assert!(fixture.collection.manifest()?.retired.is_empty());
    for (path, expected) in problem_copies.into_iter().zip(before) {
        assert_eq!(content(path)?, expected);
    }
    fixture.healthy_unchanged()
}

#[test]
fn unlisted_copies_never_take_over_a_linked_directory() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let linked = fixture.collection.slot(slot(43));
    let target = fixture.sibling.slot(slot(31));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &linked)?;
    #[cfg(windows)]
    {
        let path = |path: &Path| {
            path.display()
                .to_string()
                .trim_start_matches(r"\\?\")
                .to_owned()
        };
        let output = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(path(&linked))
            .arg(path(&target))
            .output()?;
        ensure!(
            output.status.success(),
            "could not create fixture junction: {:?}",
            output.status
        );
    }
    if let Err(error) = fixture.collection.retire() {
        assert!(
            format!("{error:#}").contains("quota inventory contains linked state"),
            "{error:#}"
        );
    }
    assert!(
        !fixture
            .collection
            .manifest()?
            .retired
            .iter()
            .any(|entry| entry.slot == slot(43))
    );
    assert_eq!(linked.canonicalize()?, target.canonicalize()?);
    fixture.healthy_unchanged()?;
    #[cfg(unix)]
    fs::remove_file(linked)?;
    #[cfg(windows)]
    fs::remove_dir(linked)?;
    Ok(())
}

#[test]
fn missing_owner_or_manifest_lock_does_not_hide_a_retained_copy() -> Result<()> {
    for lost in ["service-owner.json", "manifest.lock"] {
        let fixture = Fixture::new()?;
        let collection = &fixture.collection;
        let registration = owner_registration(&collection.owner)?;
        let retained = collection.slot(slot(1));
        let before = content(&retained)?;
        fs::remove_file(collection.directory.join(lost))?;
        assert!(
            !Collection::missing_rebuild_storage(&registration)?,
            "{lost}"
        );
        assert_eq!(content(&retained)?, before);
        fixture.healthy_unchanged()?;
    }
    Ok(())
}

#[test]
fn retirement_finishes_after_the_database_has_already_been_removed() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let old = fixture.collection.slot(slot(1));
    fs::remove_file(old.join(crate::index::DATABASE_FILE))?;
    assert!(old.join("current-owner.json").is_file());
    fixture.collection.retire()?;
    assert!(!old.exists());
    fixture.healthy_unchanged()
}

#[test]
fn listed_airx_versions_older_than_this_build_need_only_their_proved_owner() -> Result<()> {
    for (version, application, remove) in [
        (2, 0x4149_5258, true),
        (4, 0x4149_5258, true),
        (99, 0x4149_5258, false),
        (2, 0x5445_5354, false),
    ] {
        let fixture = Fixture::new()?;
        fixture.rebuild(2)?;
        let old = fixture.collection.slot(slot(1));
        let database = rusqlite::Connection::open(old.join(crate::index::DATABASE_FILE))?;
        database.pragma_update(None, "user_version", version)?;
        database.pragma_update(None, "application_id", application)?;
        drop(database);
        assert!(old.join("current-owner.json").is_file());
        fixture.collection.retire()?;
        assert_eq!(old.try_exists()?, !remove, "database version {version}");
        fixture.healthy_unchanged()?;
    }
    Ok(())
}

#[test]
fn retirement_cleans_an_empty_selection_prepared_with_verified_settings() -> Result<()> {
    let fixture = Fixture::new()?;
    let collection = &fixture.collection;
    let store = collection.selected_store()?;
    let setting = GeneratedFilesDefault::ON;
    fs::write(
        store.directory().join(GeneratedFilesDefault::FILE),
        setting.bytes()?,
    )?;
    let checksum = settings_digest(&store, &collection.owner.root)?;
    drop(store);
    fs::rename(
        collection.slot(slot(1)),
        fixture._owner.path().join("original-copy"),
    )?;
    assert!(
        collection.repair_damaged_selection(slot(2), slot(1), checksum, None, || {
            Ok(Some(RecoveryPreferences {
                roots: None,
                scan_limits: None,
                generated_files: Some(setting),
            }))
        })?
    );
    let prepared = collection.slot(slot(2));
    assert!(prepared.join(GeneratedFilesDefault::FILE).is_file());
    assert!(!prepared.join(crate::index::DATABASE_FILE).try_exists()?);
    let source = collection.selected_store()?;
    let mut replacement =
        collection.begin_replacement(slot(3), Sha256Digest::from_bytes([3; 32]))?;
    let target = replacement.store();
    let settings = copy_settings(
        &source,
        &target,
        &collection.owner.root,
        &Quota::for_store(&source)?,
    )?;
    tests::initialize(&target, &collection.owner.root, slot(3))?;
    replacement.commit(None, settings)?;
    drop(replacement);
    assert!(
        collection
            .manifest()?
            .retired
            .iter()
            .any(|entry| entry.slot == slot(2))
    );
    collection.retire()?;
    assert!(
        !prepared.try_exists()?,
        "the repair's prepared selection is still on disk"
    );
    fixture.healthy_unchanged()
}

#[test]
fn retirement_recovers_after_a_stop_with_the_database_present_and_shm_gone() -> Result<()> {
    for strict in [false, true] {
        let fixture = Fixture::new()?;
        fixture.rebuild(2)?;
        let old = fixture.collection.slot(slot(1));
        let shm = old.join("index.sqlite3-shm");
        // Recreate the disk state left by a stop just after removing the SHM.
        if shm.try_exists()? {
            fs::remove_file(&shm)?;
        }
        assert!(old.join(crate::index::DATABASE_FILE).is_file());
        assert!(!shm.try_exists()?);
        if strict {
            review_retirement(&fixture)?;
        } else {
            fixture.collection.retire()?;
        }
        assert!(!old.try_exists()?, "proof left a sidecar behind");
        fixture.healthy_unchanged()?;
    }
    Ok(())
}

fn review_retirement(fixture: &Fixture) -> Result<RetirementReport> {
    let _replacement = acquire_file(&fixture.collection.directory, "replacement.lock")?;
    fixture.collection.retire_locked()
}

#[test]
fn reviewed_retirement_keeps_an_unproved_copy_on_its_list() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let old = fixture.collection.slot(slot(1));
    fs::remove_file(old.join("current-owner.json"))?;
    fs::remove_file(old.join(crate::index::DATABASE_FILE))?;
    let objects = old.join("objects/sources");
    fs::create_dir_all(&objects)?;
    let object = objects.join(format!("{:064x}", 8));
    fs::write(&object, b"preserve unproved object")?;
    let manifest = fixture.collection.directory.join("active.json");
    let reviewed = fs::read(&manifest)?;

    let error = review_retirement(&fixture)
        .err()
        .context("reviewed cleanup forgot an unproved copy")?;
    let message = format!("{error:#}");
    assert!(
        message.contains("retired slot no longer proves index ownership")
            && message.contains(&old.display().to_string()),
        "{message}"
    );
    assert_eq!(fs::read(&manifest)?, reviewed);
    assert_eq!(fs::read(&object)?, b"preserve unproved object");
    fixture.healthy_unchanged()
}

#[test]
fn reviewed_retirement_leaves_a_copy_with_the_wrong_owner_file() -> Result<()> {
    let fixture = Fixture::new()?;
    let foreign = Fixture::new()?;
    fixture.rebuild(2)?;
    let old = fixture.collection.slot(slot(1));
    let owner = old.join("current-owner.json");
    let database = old.join(crate::index::DATABASE_FILE);
    let original = fs::read(&database)?;
    let manifest = fixture.collection.directory.join("active.json");
    let reviewed = fs::read(&manifest)?;

    for (identity, source) in [
        ("another folder", foreign.collection.slot(slot(1))),
        ("another copy", fixture.collection.slot(slot(2))),
    ] {
        let foreign_owner = fs::read(source.join("current-owner.json"))?;
        fs::write(&owner, &foreign_owner)?;
        assert!(
            review_retirement(&fixture).is_err(),
            "reviewed cleanup accepted an owner file from {identity}"
        );
        assert_eq!(fs::read(&owner)?, foreign_owner);
        assert_eq!(fs::read(&database)?, original);
        assert_eq!(fs::read(&manifest)?, reviewed);
    }
    fixture.healthy_unchanged()
}

#[test]
fn reviewed_retirement_keeps_older_airx_without_an_owner_file() -> Result<()> {
    for version in [2, 4] {
        let fixture = Fixture::new()?;
        fixture.rebuild(2)?;
        let old = fixture.collection.slot(slot(1));
        let database = old.join(crate::index::DATABASE_FILE);
        let index = rusqlite::Connection::open(&database)?;
        index.pragma_update(None, "user_version", version)?;
        index.pragma_update(None, "application_id", 0x4149_5258)?;
        drop(index);
        fs::remove_file(old.join("current-owner.json"))?;
        let original = fs::read(&database)?;
        let manifest = fixture.collection.directory.join("active.json");
        let reviewed = fs::read(&manifest)?;

        assert!(
            review_retirement(&fixture).is_err(),
            "reviewed cleanup accepted AIRX version {version} without an owner file"
        );
        assert_eq!(fs::read(&database)?, original);
        assert_eq!(fs::read(&manifest)?, reviewed);
        fixture.healthy_unchanged()?;
    }
    Ok(())
}

#[test]
fn reviewed_retirement_keeps_its_receipt_on_refusal_and_a_later_rebuild_can_publish() -> Result<()>
{
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let first = fixture.collection.slot(slot(1));
    let unknown = first.join("keep-me");
    fs::write(&unknown, b"unmanaged")?;
    let manifest = fs::read(fixture.collection.directory.join("active.json"))?;
    let error = review_retirement(&fixture)
        .err()
        .context("reviewed cleanup passed over its target")?;
    assert!(
        format!("{error:#}").contains(&first.display().to_string()),
        "{error:#}"
    );
    assert_eq!(
        fs::read(fixture.collection.directory.join("active.json"))?,
        manifest
    );
    fixture.rebuild(3)?;
    assert_eq!(fs::read(&unknown)?, b"unmanaged");
    assert_eq!(fixture.collection.manifest()?.active, slot(3));
    fixture.healthy_unchanged()?;
    fs::remove_file(&unknown)?;
    fs::write(
        first.join(crate::index::DATABASE_FILE),
        b"broken SQLite header",
    )?;
    review_retirement(&fixture)?;
    assert!(!first.exists());
    fixture.healthy_unchanged()
}

#[test]
fn a_hard_link_stays_untouched_while_another_listed_copy_is_retired() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let original = fixture._owner.path().join("protected");
    fs::write(&original, b"protected bytes")?;
    let linked = fixture.collection.slot(slot(1)).join("roots.json");
    fs::hard_link(&original, &linked)?;
    fixture.rebuild(3)?;
    fixture.collection.retire()?;
    assert_eq!(fs::read(&original)?, b"protected bytes");
    assert_eq!(fs::read(&linked)?, b"protected bytes");
    assert!(!fixture.collection.slot(slot(2)).exists());
    fixture.healthy_unchanged()
}

#[test]
fn incompatible_inventory_at_capacity_preserves_files_and_releases_a_rebuild_place() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut preserved = Vec::new();
    for next in 2..=13 {
        let old = fixture
            .collection
            .slot(fixture.collection.manifest()?.active);
        let unknown = old.join("unknown");
        fs::write(&unknown, b"keep independent files")?;
        preserved.push(unknown);
        fixture.rebuild(next)?;
        fixture.collection.retire()?;
        assert!(fixture.collection.manifest()?.retired.len() <= MAX_RETIRED);
        fixture.healthy_unchanged()?;
    }
    for file in preserved {
        assert_eq!(fs::read(file)?, b"keep independent files");
    }
    Ok(())
}

#[test]
fn a_copy_without_ownership_proof_is_preserved_and_logged_once() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.rebuild(2)?;
    let old = fixture.collection.slot(slot(1));
    fs::remove_file(old.join("current-owner.json"))?;
    fs::remove_file(old.join(crate::index::DATABASE_FILE))?;
    let objects = old.join("objects/sources");
    fs::create_dir_all(&objects)?;
    let object = objects.join(format!("{:064x}", 8));
    fs::write(&object, b"preserve unproved object")?;
    let notices = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    crate::diagnostics::with_private_index_maintenance_log(
        {
            let notices = notices.clone();
            move |error| {
                if error.is::<PreservedRetirementCopy>() {
                    notices.borrow_mut().push(format!("{error:#}"));
                }
            }
        },
        || -> Result<()> {
            fixture.collection.retire()?;
            fixture.collection.retire()?;
            Ok(())
        },
    )?;
    let notices = notices.borrow();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains(&old.display().to_string()));
    assert!(fixture.collection.manifest()?.retired.is_empty());
    assert_eq!(fs::read(&object)?, b"preserve unproved object");
    fixture.healthy_unchanged()
}

#[test]
fn interruption_after_each_retirement_deletion_resumes_in_both_modes() -> Result<()> {
    fn candidate() -> Result<(Fixture, PathBuf)> {
        let fixture = Fixture::new()?;
        fixture.rebuild(2)?;
        let old = fixture.collection.slot(slot(1));
        let objects = old.join("objects/sources");
        fs::create_dir_all(&objects)?;
        fs::write(objects.join(format!("{:064x}", 8)), b"old object")?;
        Ok((fixture, old))
    }

    let (control, _) = candidate()?;
    let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    REMOVAL_STEPS.set(Some(Box::new({
        let observed = observed.clone();
        move |step, path| {
            observed
                .borrow_mut()
                .push((step, path.file_name().unwrap().to_owned()));
            Ok(())
        }
    })));
    let result = control.collection.retire();
    REMOVAL_STEPS.take();
    result?;
    let stages = observed.borrow();
    assert!(
        stages
            .iter()
            .any(|(step, file)| *step == "retirement file removed"
                && file == crate::index::DATABASE_FILE)
    );
    assert!(
        stages
            .iter()
            .any(|(step, _)| *step == "retirement subdirectory removed")
    );
    assert!(
        stages
            .iter()
            .any(|(step, _)| *step == "retirement proof removed")
    );
    assert_eq!(
        stages.last().map(|step| step.0),
        Some("retirement directory removed")
    );

    for strict in [false, true] {
        for stop in 1..=stages.len() {
            let (fixture, old) = candidate()?;
            let hit = std::rc::Rc::new(std::cell::Cell::new(0));
            REMOVAL_STEPS.set(Some(Box::new({
                let hit = hit.clone();
                move |_, _| {
                    hit.set(hit.get() + 1);
                    ensure!(hit.get() != stop, "interrupted after deletion step {stop}");
                    Ok(())
                }
            })));
            let result = if strict {
                review_retirement(&fixture)
            } else {
                fixture.collection.retire()
            };
            REMOVAL_STEPS.take();
            assert_eq!(hit.get(), stop);
            if strict {
                let error = result
                    .err()
                    .context("reviewed retirement swallowed the stop")?;
                assert!(format!("{error:#}").contains("interrupted after deletion step"));
            } else {
                result?;
            }
            assert_eq!(fixture.collection.manifest()?.retired.len(), 1);
            if strict {
                review_retirement(&fixture)?;
            } else {
                fixture.collection.retire()?;
            }
            assert!(
                !old.exists(),
                "{strict}: after step {stop} ({:?}); remaining: {:?}",
                stages[stop - 1],
                fs::read_dir(&old)?
                    .map(|entry| entry.map(|entry| entry.file_name()))
                    .collect::<std::io::Result<Vec<_>>>()?
            );
            assert!(fixture.collection.manifest()?.retired.is_empty());
            fixture.healthy_unchanged()?;
        }
    }
    Ok(())
}

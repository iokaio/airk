// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::{
    FileStore,
    quota::Quota,
    service::collection::{
        Collection, copy_settings, restore_generated_files_setting as restore, settings_digest,
    },
};
use airk_core::identity::Incarnation;

const FILE: &str = "generated-files.json";
const ON: &[u8] = br#"{"schema":1,"rule":1}"#;

#[test]
fn a_missing_setting_only_suggests_and_a_damaged_one_is_a_named_error() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join(FILE);
    assert_eq!(load(folder.path())?, None);
    fs::write(&path, ON)?;
    assert_eq!(load(folder.path())?, Some(GeneratedFilesDefault::ON));
    let long = vec![b' '; 300];
    for damaged in [
        &b""[..],
        b"{",
        br#"{"schema":2,"rule":1}"#,
        br#"{"schema":1,"rule":2}"#,
        br#"{"schema":1}"#,
        br#"{"schema":1,"rule":1,"on":false}"#,
        &long,
    ] {
        fs::write(&path, damaged)?;
        let error = load(folder.path()).unwrap_err();
        assert!(
            format!("{error:#}").contains("setting for generated files"),
            "{error:#}"
        );
    }
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    assert!(load(folder.path()).is_err());
    Ok(())
}

struct Fixture {
    _folder: tempfile::TempDir,
    root: String,
    collection: Collection,
    store: FileStore,
}

fn fixture() -> Result<Fixture> {
    let folder = tempfile::tempdir()?;
    let (data, source) = (folder.path().join("data"), folder.path().join("source"));
    fs::create_dir(&data)?;
    fs::create_dir(&source)?;
    let root = source.canonicalize()?.to_str().unwrap().to_owned();
    let slot = Incarnation::from_bytes([17; 16]);
    let collection = Collection::initialize(&data, &root, "fixture", slot)?;
    let store = collection.selected_store()?;
    drop(store.lock()?);
    Ok(Fixture {
        _folder: folder,
        root,
        collection,
        store,
    })
}

#[test]
fn a_move_copies_the_setting_or_its_absence() -> Result<()> {
    for present in [false, true] {
        let fixture = fixture()?;
        let source = &fixture.store;
        let without = settings_digest(source, &fixture.root)?;
        if present {
            fs::write(source.directory().join(FILE), ON)?;
        }
        let digest = settings_digest(source, &fixture.root)?;
        // An index without the file keeps the digest that it always had.
        assert_eq!(digest == without, !present);
        let slot = Incarnation::from_bytes([18; 16]).to_string();
        let target = source.directory().parent().unwrap().join(slot);
        fs::create_dir(&target)?;
        let target = FileStore::new(target);
        let quota = Quota::for_store(source)?;
        assert_eq!(
            copy_settings(source, &target, &fixture.root, &quota)?,
            digest
        );
        assert_eq!(
            fs::read(target.directory().join(FILE)).ok(),
            present.then(|| ON.to_vec())
        );
    }
    Ok(())
}

#[test]
fn a_capture_names_the_setting_only_where_it_is_present() -> Result<()> {
    let fixture = fixture()?;
    let names = |files: &crate::service::collection::CapturedCollectionSettings| {
        files.files().map(|(name, _)| name).collect::<Vec<_>>()
    };
    let older = [
        "roots.json",
        "extraction-policy.json",
        "compression-policy.json",
        "scan-limits.json",
    ];
    let collection = &fixture.collection;
    assert_eq!(names(&collection.capture_saved_settings()?), older);
    assert_eq!(
        names(&collection.capture_clean_break_preferences(true)?),
        older
    );
    let path = fixture.store.directory().join(FILE);
    fs::write(&path, ON)?;
    for captured in [
        collection.capture_saved_settings()?,
        collection.capture_clean_break_preferences(true)?,
    ] {
        assert_eq!(names(&captured)[..4], older);
        assert_eq!(captured.files().last(), Some((FILE, Some(ON))));
    }
    fs::write(&path, br#"{"schema":1,"rule":9}"#)?;
    assert!(collection.capture_saved_settings().is_err());
    assert!(collection.capture_clean_break_preferences(true).is_err());
    assert!(settings_digest(&fixture.store, &fixture.root).is_err());
    Ok(())
}

#[test]
fn a_rebuilt_index_gets_the_setting_of_the_old_one() -> Result<()> {
    let fixture = fixture()?;
    let directory = fixture.store.directory();
    restore(&fixture.store, None)?;
    assert_eq!(load(directory)?, None);
    restore(&fixture.store, Some(GeneratedFilesDefault::ON))?;
    assert_eq!(fs::read(directory.join(FILE))?, ON);
    restore(&fixture.store, Some(GeneratedFilesDefault::ON))?;
    restore(&fixture.store, None)?;
    assert!(!directory.join(FILE).exists());
    Ok(())
}

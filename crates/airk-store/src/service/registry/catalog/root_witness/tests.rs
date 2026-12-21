// SPDX-License-Identifier: Apache-2.0
use super::{super::fixture::library, *};
use airk_core::identity::Incarnation;
use std::fs;

fn witness(root: &Path) -> Option<RootWitness> {
    Disk::Now
        .witness(root)
        .expect("asking now never misses an answer")
}

#[test]
fn the_witness_names_one_directory_at_one_path() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    let (first, second) = (base.join("first"), base.join("second"));
    for root in [&first, &second] {
        fs::create_dir(root)?;
    }
    let reviewed = witness(&first).context("first root")?;
    fs::write(first.join("note.md"), "# Note\n")?;
    assert_eq!(witness(&first), Some(reviewed), "its files do not count");
    assert_ne!(witness(&second), Some(reviewed));
    let away = base.join("away");
    fs::rename(&first, &away)?;
    assert_eq!(witness(&first), None, "nothing is there");
    assert_ne!(witness(&away), Some(reviewed), "the path counts");
    fs::create_dir(&first)?;
    assert_ne!(witness(&first), Some(reviewed), "a new directory");
    fs::remove_dir(&first)?;
    fs::rename(&away, &first)?;
    assert_eq!(witness(&first), Some(reviewed));
    Ok(())
}

/// A read looks at a place that no scan examines again.
#[test]
fn a_look_says_what_is_there_now_and_ends_with_its_reader() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    let root = base.join("docs");
    fs::create_dir_all(root.join("guide"))?;
    let paths = ["", "guide", "missing"].map(String::from);
    let seen = |root: &Path| {
        let look = look_at(root, &paths, &|| true).unwrap();
        (look.witness, look.directories)
    };
    let reviewed = witness(&root);
    assert!(reviewed.is_some());
    assert_eq!(seen(&root), (reviewed, vec![true, true, false]));
    fs::remove_dir(root.join("guide"))?;
    assert_eq!(seen(&root), (reviewed, vec![true, false, false]));
    fs::rename(&root, base.join("moved"))?;
    assert_eq!(seen(&root), (None, vec![false; 3]));
    // The reader leaves before the first call, or before any later one. It is
    // asked once before each: the root, `""`, then `guide` in two steps.
    fs::create_dir_all(root.join("guide"))?;
    for steps in 0..=5 {
        let asked = std::cell::Cell::new(0);
        let waits = || {
            asked.set(asked.get() + 1);
            asked.get() <= steps
        };
        let look = look_at(&root, &paths[..2], &waits);
        assert_eq!(look.is_some(), steps >= 4, "{steps}");
        assert_eq!(asked.get(), (steps + 1).min(4), "{steps}");
    }
    Ok(())
}

#[test]
fn a_location_is_a_directory_that_no_link_leads_to() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::create_dir_all(root.join("docs/guide"))?;
    fs::write(root.join("docs/file.md"), "# File\n")?;
    for (path, expected) in [
        ("", true),
        ("docs", true),
        ("docs/guide", true),
        ("docs/file.md", false),
        ("docs/file.md/below", false),
        ("missing", false),
    ] {
        assert_eq!(directory(&root, path), expected, "{path}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("docs"), root.join("link"))?;
        assert!(!directory(&root, "link") && !directory(&root, "link/guide"));
    }
    Ok(())
}

/// The witness covers the spelling that the system returns for a directory,
/// so a rename that changes only case gives another witness, and a location
/// is named as the system spells it however it was typed.
#[test]
fn a_case_only_rename_gives_another_witness() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::create_dir_all(root.join("Docs/Private"))?;
    let (spelled, reviewed) = located(&root, "Docs/Private").context("located")?;
    assert_eq!(spelled, "Docs/Private");
    fs::rename(root.join("Docs/Private"), root.join("Docs/private"))?;
    let (renamed, after) = located(&root, "Docs/private").context("renamed")?;
    assert_eq!(renamed, "Docs/private");
    assert_ne!(after, reviewed, "the canonical spelling changed");
    if cfg!(any(windows, target_os = "macos")) {
        let typed = located(&root, "DOCS/PRIVATE").context("another case")?;
        assert_eq!(typed, (renamed, after), "the system's spelling is stored");
    } else {
        assert_eq!(located(&root, "Docs/Private"), None, "exact on Linux");
    }
    Ok(())
}

#[test]
fn a_registered_root_is_present_pending_or_removed() -> Result<()> {
    let (_temp, registry, [docs]) = library(["docs"])?;
    let db = &registry.connection;
    let found = |source| registered(db, docs.index, source);
    assert!(matches!(
        found(docs.source)?,
        Registered::At(path) if Path::new(&path) == docs.root
    ));
    let other = SourceRootId::from_identity(Incarnation::from_bytes([90; 16]));
    assert!(matches!(found(other)?, Registered::Removed));
    for (state, pending) in [("pending_metadata", true), ("complete", false)] {
        db.execute(
            "UPDATE index_definitions SET source_import_state=?1",
            [state],
        )?;
        assert_eq!(matches!(found(docs.source)?, Registered::Pending), pending);
    }
    for change in [
        "UPDATE index_sources SET enabled=0",
        "UPDATE index_definitions SET tombstone=1",
    ] {
        db.execute(change, [])?;
        assert!(matches!(found(docs.source)?, Registered::Removed));
    }
    Ok(())
}

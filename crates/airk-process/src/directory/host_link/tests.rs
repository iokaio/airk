// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{fs, os::unix::fs::symlink, path::Path};

/// `/var/run` is root's own link to `/run` on the supported Linux systems.
fn require_the_systems_link() -> io::Result<()> {
    let link = fs::symlink_metadata("/var/run")?;
    assert!(
        link.file_type().is_symlink() && link.uid() == 0,
        "this test needs root's link /var/run -> /run"
    );
    Ok(())
}

#[test]
fn a_roots_link_above_the_opened_folder_leads_to_it() -> io::Result<()> {
    require_the_systems_link()?;
    let through = OpenedDirectory::open(Path::new("/var/run/lock"))?;
    assert_eq!(
        through.identity()?,
        OpenedDirectory::open(Path::new("/run/lock"))?.identity()?
    );
    // The pinned folders are `/run` and `/`, those of the link's target.
    assert_eq!(through.ancestor_files().count(), 2);
    Ok(())
}

#[test]
fn a_roots_link_as_the_opened_folder_or_as_a_child_still_refuses() -> io::Result<()> {
    require_the_systems_link()?;
    let opened = OpenedDirectory::open(Path::new("/var/run"));
    assert_eq!(opened.unwrap_err().kind(), io::ErrorKind::NotADirectory);
    let child = OpenedDirectory::open(Path::new("/var"))?.open_child(OsStr::new("run"));
    assert_eq!(child.unwrap_err().kind(), io::ErrorKind::NotADirectory);
    Ok(())
}

#[test]
fn only_a_link_that_the_administrator_alone_can_change_is_a_host_link() {
    let system = (0, 0o40755);
    assert!(only_the_administrator(1000, 0, &[system, system]));
    // Another account, or this one, made the link.
    assert!(!only_the_administrator(1000, 1001, &[system]));
    assert!(!only_the_administrator(1000, 1000, &[system]));
    for folder in [
        // The home folder of this account, above everything that AIRK makes.
        (1000, 0o40700),
        // The folder of another account.
        (1001, 0o40755),
        // A group or every account may add and rename names, sticky or not.
        (0, 0o40775),
        (0, 0o40757),
        (0, 0o41777),
    ] {
        assert!(!only_the_administrator(1000, 0, &[folder, system]));
        assert!(!only_the_administrator(1000, 0, &[system, folder, system]));
    }
    // Root also owns what AIRK makes, so nothing sets its links apart.
    assert!(!only_the_administrator(0, 0, &[system]));
}

fn every_link(_: u32, _: &[(u32, u32)]) -> bool {
    true
}

/// The resolution alone: links of the test stand in for the administrator's.
#[test]
fn a_trusted_link_resolves_as_the_system_resolves_it() -> io::Result<()> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().canonicalize()?;
    fs::create_dir_all(root.join("real/child"))?;
    fs::create_dir(root.join("deep"))?;
    symlink("real", root.join("relative"))?;
    symlink("../real", root.join("deep/above"))?;
    symlink(root.join("real"), root.join("absolute"))?;
    symlink("deep/above", root.join("chain"))?;
    let trusting = |name: &str| OpenedDirectory::walk(&root.join(name), Ok, every_link);
    let expected = OpenedDirectory::open(&root.join("real/child"))?.identity()?;
    for link in ["relative", "deep/above", "absolute", "chain"] {
        assert_eq!(trusting(&format!("{link}/child"))?.identity()?, expected);
        assert!(trusting(link).is_err(), "{link} is the opened folder");
        // The test's account made the link, so `open` refuses it.
        assert!(OpenedDirectory::open(&root.join(link).join("child")).is_err());
    }

    symlink("missing", root.join("dangling"))?;
    assert_eq!(
        trusting("dangling/child").unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    symlink("again", root.join("loop"))?;
    symlink("loop", root.join("again"))?;
    assert_eq!(
        trusting("loop/child").unwrap_err().kind(),
        io::ErrorKind::NotADirectory
    );
    Ok(())
}

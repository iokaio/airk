// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::identity::Incarnation;
use std::fs;

fn id(n: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([n; 16]))
}

type Found = (Vec<(SourceRootId, SourceRootId, String)>, usize);

fn found(roots: &[(SourceRootId, PathBuf)]) -> Found {
    let Relations {
        overlaps, unproven, ..
    } = relations(roots);
    let mut overlaps: Vec<_> = overlaps
        .into_iter()
        .map(|row| (row.outer, row.inner, row.path))
        .collect();
    overlaps.sort();
    (overlaps, unproven.len())
}

#[test]
fn a_root_holds_what_lies_below_it_in_either_order() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    fs::create_dir_all(base.join("docs/guide/api"))?;
    fs::create_dir(base.join("docs-2"))?;
    let docs = (id(1), base.join("docs"));
    let api = (id(2), base.join("docs/guide/api"));
    let sibling = (id(3), base.join("docs-2"));
    let nested = (vec![(id(1), id(2), "guide/api".to_owned())], 0);
    assert_eq!(found(&[docs.clone(), api.clone(), sibling.clone()]), nested);
    assert_eq!(found(&[sibling, api, docs.clone()]), nested);
    // Two registrations of one directory hold each other.
    assert_eq!(
        found(&[docs.clone(), (id(4), docs.1)]),
        (
            vec![(id(1), id(4), String::new()), (id(4), id(1), String::new())],
            0
        )
    );
    Ok(())
}

/// A missing root is placed through its nearest existing directory.
#[test]
fn a_missing_root_is_placed_through_its_nearest_directory() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    fs::create_dir(base.join("docs"))?;
    let docs = (id(1), base.join("docs"));
    assert_eq!(
        found(&[docs.clone(), (id(2), base.join("docs/gone/api"))]),
        (vec![(id(1), id(2), "gone/api".to_owned())], 0)
    );
    assert_eq!(
        found(&[docs.clone(), (id(2), base.join("gone"))]),
        (vec![], 0)
    );
    assert_eq!(
        found(&[(id(2), base.join("gone")), (id(3), base.join("gone/api"))]),
        (vec![(id(2), id(3), "api".to_owned())], 0)
    );
    // Two missing names that differ only in case. Linux names them apart only
    // on a file system that matches names exactly, which depends on where the
    // temporary directory is.
    let cased = found(&[(id(2), base.join("Gone")), (id(3), base.join("gone/api"))]);
    assert!(cased.0.is_empty());
    if !cfg!(target_os = "linux") {
        assert_eq!(cased.1, 1, "maybe one directory");
    }
    Ok(())
}

/// A mount is placed below a root through the directory objects above the
/// mount point, so another spelling of the root still finds it, and a mount
/// point whose objects cannot be read may lie below any root.
#[cfg(not(target_os = "linux"))]
#[test]
fn a_mount_below_a_root_is_found_through_its_objects() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    fs::create_dir_all(base.join("docs/guide/mounted"))?;
    fs::create_dir_all(base.join("other/mounted"))?;
    let below = |mount: PathBuf| -> Result<bool> {
        let mut system = System {
            objects: std::collections::BTreeMap::new(),
            mounts: Some(vec![mount]),
        };
        Ok(system.locate(base.join("docs"), &|| true)?.mounted_below)
    };
    assert!(below(base.join("docs/guide/mounted"))?);
    assert!(!below(base.join("other/mounted"))?);
    assert!(!below(base.join("docs"))?, "the root itself");
    assert!(
        below(base.join("gone/mounted"))?,
        "objects that cannot be read"
    );
    // The volume here folds case, and the table may name the mount so.
    assert!(below(base.join("DOCS/Guide/mounted"))?);
    Ok(())
}

/// Two spellings of one directory name one directory.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn two_spellings_of_one_directory_hold_each_other() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    fs::create_dir_all(base.join("docs/guide"))?;
    let upper = base.join("DOCS");
    assert_eq!(
        found(&[(id(1), base.join("docs")), (id(2), upper.join("GUIDE"))]),
        (vec![(id(1), id(2), "guide".to_owned())], 0)
    );
    assert_eq!(
        found(&[(id(1), base.join("docs")), (id(2), upper)]),
        (
            vec![(id(1), id(2), String::new()), (id(2), id(1), String::new())],
            0
        )
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_root_behind_a_link_is_the_directory_itself() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    fs::create_dir_all(base.join("docs/guide"))?;
    std::os::unix::fs::symlink(base.join("docs/guide"), base.join("link"))?;
    assert_eq!(
        found(&[(id(1), base.join("docs")), (id(2), base.join("link"))]),
        (vec![(id(1), id(2), "guide".to_owned())], 0)
    );
    // Two paths to one directory.
    std::os::unix::fs::symlink(base.join("docs"), base.join("again"))?;
    assert_eq!(
        found(&[(id(1), base.join("docs")), (id(2), base.join("again"))]),
        (
            vec![(id(1), id(2), String::new()), (id(2), id(1), String::new())],
            0
        )
    );
    Ok(())
}

/// A missing root below a link is placed where the link leads; below a link
/// that leads nowhere it has no known place.
#[cfg(unix)]
#[test]
fn a_missing_root_behind_a_link_is_placed_where_the_link_leads() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    fs::create_dir(base.join("docs"))?;
    std::os::unix::fs::symlink(base.join("docs"), base.join("link"))?;
    std::os::unix::fs::symlink(base.join("nothing"), base.join("nowhere"))?;
    let docs = (id(1), base.join("docs"));
    assert_eq!(
        found(&[docs.clone(), (id(2), base.join("link/gone"))]),
        (vec![(id(1), id(2), "gone".to_owned())], 0)
    );
    for lost in ["nowhere", "nowhere/gone"] {
        assert_eq!(
            found(&[docs.clone(), (id(2), base.join(lost))]),
            (vec![], 1),
            "{lost}"
        );
    }
    Ok(())
}

/// A volume that changes between two directories leaves the pair uncertain,
/// beside the overlap that was proved.
#[cfg(not(target_os = "linux"))]
#[test]
fn an_overlap_across_a_volume_change_is_also_uncertain() {
    let at = |path: &str, objects: Vec<(u64, u128)>| {
        Place::At(
            Here {
                path: PathBuf::from(path),
                objects,
                share: (1, 1),
                local: true,
                mounted_below: false,
            },
            Vec::new(),
        )
    };
    let outer = at("top/a", vec![(1, 10), (1, 1)]);
    let same = at("top/a/b", vec![(1, 30), (1, 10), (1, 1)]);
    let mounted = at("top/a/b", vec![(2, 30), (1, 10), (1, 1)]);
    let held = Relation {
        inner: Some("b".into()),
        ..Relation::default()
    };
    assert_eq!(relate(&outer, &same), held);
    assert_eq!(
        relate(&outer, &mounted),
        Relation {
            uncertain: true,
            ..held
        }
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_network_share_is_comparable_only_with_itself() {
    let here = |share: (u64, u128), local| Here {
        path: PathBuf::from("root"),
        objects: vec![(share.0, 100), share],
        share,
        local,
        mounted_below: false,
    };
    let (disk, other) = (here((1, 5), true), here((2, 5), true));
    let (share, shared) = (here((3, 5), false), here((3, 5), false));
    let elsewhere = here((4, 5), false);
    assert!(disk.apart(&other));
    assert!(share.apart(&shared));
    for (a, b) in [(&disk, &share), (&share, &disk), (&share, &elsewhere)] {
        assert!(!a.apart(b));
    }
}

/// The table lines are written out from `proc_pid_mountinfo(5)`.
#[cfg(target_os = "linux")]
mod linux {
    use super::*;

    const TABLE: &str = r"22 1 8:1 / / rw,relatime - ext4 /dev/sda1 rw
30 22 8:1 /home/me/docs /mnt/a\040copy rw shared:1 - ext4 /dev/sda1 rw
31 22 0:40 / /home/me/docs/remote rw - nfs4 server:/export rw
32 22 8:2 / /home/me/docs/data rw - xfs /dev/sdb1 rw
33 22 0:50 / /mnt/c rw - 9p C:\134 rw,aname=drvfs;path=C:\;uid=1000
34 22 0:51 / /mnt/host rw - 9p host rw,trans=virtio
";

    /// Distinct objects for every directory above `path`, named by `alias`
    /// where two spellings are one directory.
    fn chain(path: &str, alias: &[(&str, &str)]) -> Vec<(u64, u128)> {
        use std::hash::{Hash, Hasher};
        Path::new(path)
            .ancestors()
            .map(|above| {
                let above = above.to_str().unwrap_or_default();
                let named = alias
                    .iter()
                    .find(|(spelled, _)| *spelled == above)
                    .map_or(above, |(_, directory)| *directory);
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                named.hash(&mut hasher);
                (1, u128::from(hasher.finish()))
            })
            .collect()
    }

    fn here(path: &str) -> Result<Here> {
        super::here(
            &mounts(TABLE)?,
            PathBuf::from(path),
            chain(path, &[]),
            |_| true,
        )
    }

    fn at(path: &str) -> Result<Place> {
        Ok(Place::At(here(path)?, Vec::new()))
    }

    #[test]
    fn a_bind_mount_shows_the_directory_that_it_copies() -> Result<()> {
        let (docs, copy) = (here("/home/me/docs/guide")?, here("/mnt/a copy/guide/api")?);
        assert_eq!(docs.holds(&copy), Some(("api".into(), false)));
        assert_eq!(copy.holds(&docs), None);
        Ok(())
    }

    /// A mount below either root leaves the pair uncertain, and so does a
    /// mount between a root and one that it holds.
    #[test]
    fn a_mount_below_or_between_roots_is_uncertain() -> Result<()> {
        assert!(here("/home/me/docs")?.mounted_below);
        assert!(!here("/home/me/docs/guide")?.mounted_below);
        assert_eq!(
            relate(&at("/home/me/docs")?, &at("/home/me/docs/guide")?),
            Relation {
                inner: Some("guide".into()),
                uncertain: true,
                ..Relation::default()
            },
            "the overlap that was proved stays"
        );
        assert_eq!(
            relate(&at("/srv")?, &at("/home/me/docs")?),
            Relation {
                uncertain: true,
                ..Relation::default()
            }
        );
        let (home, set) = (here("/home/me/guide")?, here("/home/me/docs/data/set")?);
        assert_eq!(home.holds(&set), None);
        let (me, set) = (here("/home/me")?, here("/home/me/docs/data/set")?);
        assert_eq!(me.holds(&set), Some(("docs/data/set".into(), true)));
        assert_eq!(
            relate(&at("/srv")?, &at("/opt")?),
            Relation::default(),
            "no mount near either"
        );
        Ok(())
    }

    #[test]
    fn only_types_that_show_their_own_files_are_proved_separate() -> Result<()> {
        let src = here("/srv")?;
        assert!(src.apart(&here("/opt")?));
        assert!(src.apart(&here("/home/me/docs/data")?));
        assert!(src.apart(&here("/mnt/c/work")?), "a Windows drive");
        assert!(!src.apart(&here("/mnt/host/work")?));
        assert!(!src.apart(&here("/home/me/docs/remote")?));
        Ok(())
    }

    /// The device of the directory must be the device of the chosen mount, and
    /// a mount hidden by a later one above it is never chosen.
    #[test]
    fn a_root_is_placed_only_on_the_mount_that_shows_it() -> Result<()> {
        let table = mounts(TABLE)?;
        let data = &table[3];
        assert!(data.shows((8 << 8) | 2));
        assert!(!data.shows((8 << 8) | 1));
        let nvme = mounts("40 22 259:3 / /n rw - ext4 /dev/nvme0n1p3 rw\n")?;
        assert!(nvme[0].shows(66_307), "glibc makedev(259, 3)");
        assert!(
            super::here(
                &table,
                PathBuf::from("/home/me/docs/data/set"),
                Vec::new(),
                |mount| mount.shows((8 << 8) | 1)
            )
            .is_err()
        );
        let hidden = format!("{TABLE}35 22 8:3 / /home rw - ext4 /dev/sdc1 rw\n");
        let hidden = mounts(&hidden)?;
        let place = |path: &str| super::here(&hidden, PathBuf::from(path), Vec::new(), |_| true);
        assert!(place("/home/me/docs/data/x").is_err());
        assert!(place("/home/me/other").is_ok());
        Ok(())
    }

    /// The lines of one table for the cases below.
    fn table(lines: &[&str]) -> Result<Vec<Mount>> {
        mounts(
            &lines
                .iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>(),
        )
    }

    /// Where a file system may fold case, a difference in names is no proof
    /// that two directories differ; the objects decide, and without objects
    /// that cover every directory above, the pair is uncertain.
    #[test]
    fn positions_that_differ_only_by_name_are_proved_by_their_objects() -> Result<()> {
        for (kind, exact) in [("ext4", false), ("btrfs", true)] {
            // The mount shows a directory inside its file system, so the
            // objects above a root are not all of its directories.
            let mounts = table(&[&format!("22 1 8:1 /vol / rw - {kind} /dev/sda1 rw")])?;
            let place = |path: &str, alias: &[(&str, &str)]| -> Result<Place> {
                Ok(Place::At(
                    super::here(&mounts, PathBuf::from(path), chain(path, alias), |_| true)?,
                    Vec::new(),
                ))
            };
            let (docs, guide) = (place("/x/Docs", &[])?, place("/x/docs/guide", &[])?);
            assert_eq!(
                relate(&docs, &guide),
                Relation {
                    uncertain: !exact,
                    ..Relation::default()
                },
                "{kind}"
            );
            // Missing names cannot supply a directory identity.
            let parent = super::here(&mounts, "/x".into(), chain("/x", &[]), |_| true)?;
            let missing = Place::At(parent.clone(), vec!["Docs".into()]);
            let below = Place::At(parent, vec!["docs".into(), "guide".into()]);
            assert_eq!(
                relate(&missing, &below),
                Relation {
                    uncertain: !exact,
                    ..Relation::default()
                },
                "{kind}, missing paths"
            );
            // The objects show that the two spellings are one directory.
            let one = [("/x/Docs", "/x/docs")];
            let (docs, guide) = (place("/x/Docs", &one)?, place("/x/docs/guide", &one)?);
            assert_eq!(
                relate(&docs, &guide),
                Relation {
                    inner: Some("guide".into()),
                    ..Relation::default()
                },
                "{kind}"
            );
        }
        Ok(())
    }

    /// Mounts stacked at one place are told apart by their IDs. When two of
    /// them share a device, the device cannot tell which one shows the root.
    #[test]
    fn mounts_of_one_device_stacked_at_one_place_are_uncertain() -> Result<()> {
        let mounts = table(&[
            "22 1 8:1 / / rw - ext4 /dev/sda1 rw",
            "40 22 8:5 / /mnt/s rw - ext4 /dev/sdb1 rw",
            "41 40 8:6 / /mnt/s rw - xfs /dev/sdc1 rw",
        ])?;
        let shown = super::here(&mounts, PathBuf::from("/mnt/s/x"), Vec::new(), |mount| {
            mount.shows((8 << 8) | 6)
        })?;
        assert_eq!(shown.position.device, "8:6", "the top of the stack");
        let shared = table(&[
            "22 1 8:1 / / rw - ext4 /dev/sda1 rw",
            "40 22 8:1 /a /mnt/s rw - ext4 /dev/sda1 rw",
            "41 40 8:1 /b /mnt/s rw - ext4 /dev/sda1 rw",
        ])?;
        // `Observer::place` gives such a root no known place.
        assert!(super::here(&shared, PathBuf::from("/mnt/s/x"), Vec::new(), |_| true).is_err());
        Ok(())
    }

    /// A mount below a root is found when the table spells a directory above
    /// it in another case, unless the file system matches names exactly.
    #[test]
    fn a_mount_named_through_another_spelling_of_the_root_is_below_it() -> Result<()> {
        for (kind, below) in [("ext4", true), ("btrfs", false)] {
            let mounts = table(&[
                &format!("22 1 8:1 / / rw - {kind} /dev/sda1 rw"),
                "40 22 8:5 / /home/Me/docs/m rw - ext4 /dev/sdb1 rw",
            ])?;
            let docs = super::here(
                &mounts,
                PathBuf::from("/home/me/docs"),
                chain("/home/me/docs", &[]),
                |_| true,
            )?;
            assert_eq!(docs.mounted_below, below, "{kind}");
        }
        Ok(())
    }

    #[test]
    fn a_damaged_table_proves_nothing() {
        for text in [
            "22 1 8:1 / / rw",
            "22 1 8:1 - ext4",
            r"22 1 8:1 / /a\9 rw - ext4 a rw",
        ] {
            assert!(mounts(text).is_err(), "{text}");
        }
    }
}

#[cfg(windows)]
#[test]
fn a_junction_and_subst_share_the_same_availability_containment() -> Result<()> {
    use airk_core::{
        agent_availability::{AvailabilitySnapshot, DenialCause, FolderPolicy},
        index_catalog::IndexId,
        location_selection::Location,
    };
    use std::{os::windows::process::CommandExt, process::Command};

    struct Mapping(String);
    impl Drop for Mapping {
        fn drop(&mut self) {
            let _ = Command::new("subst.exe")
                .args([self.0.as_str(), "/D"])
                .creation_flags(0x0800_0000)
                .status();
        }
    }

    let fixture = tempfile::tempdir()?;
    let root = fixture.path().join("source");
    fs::create_dir_all(root.join("hidden"))?;
    fs::create_dir(root.join("open"))?;
    let junction = fixture.path().join("junction");
    let made = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&root)
        .creation_flags(0x0800_0000)
        .output()?;
    assert!(made.status.success(), "{made:?}");
    let letter = ('J'..='Z')
        .find(|letter| !Path::new(&format!("{letter}:/")).exists())
        .context("no free drive letter for the alias fixture")?;
    let drive = format!("{letter}:");
    let made = Command::new("subst.exe")
        .arg(&drive)
        .arg(&root)
        .creation_flags(0x0800_0000)
        .output()?;
    if !made.status.success() {
        fs::remove_dir(&junction)?;
        anyhow::bail!("SUBST failed: {made:?}");
    }
    let _mapping = Mapping(drive.clone());
    let alias = PathBuf::from(format!("{drive}\\"));
    let mut observer = Observer::new();
    assert!(!observer.separate(&junction, &alias));
    let (outer, inner) = (id(11), id(12));
    let observed = relations(&[(outer, junction.clone()), (inner, alias.join("hidden"))]);
    fs::remove_dir(&junction)?;

    assert!(observed.unproven.is_empty());
    assert!(observed.ambiguous.is_empty());
    let overlap = observed.overlaps.as_slice();
    assert!(
        matches!(overlap, [row] if row.outer == outer && row.inner == inner && row.path == "hidden")
    );
    let index = |n| IndexId::from_identity(Incarnation::from_bytes([n; 16]));
    let mut folders = [
        FolderPolicy {
            index_id: index(1),
            roots: BTreeSet::from([outer]),
            available: true,
            exclusions: vec![],
        },
        FolderPolicy {
            index_id: index(2),
            roots: BTreeSet::from([inner]),
            available: false,
            exclusions: vec![],
        },
    ];
    let path = |path: &str| Location {
        index_id: index(1),
        source_root_id: outer,
        path: path.into(),
    };
    let denied = AvailabilitySnapshot::project(1, &folders, overlap, &observed.ambiguous);
    assert!(!denied.permits(&path("hidden/file.md")));
    assert!(denied.permits(&path("open/file.md")));
    assert!(
        denied
            .denials(index(1))
            .iter()
            .any(|row| row.at == path("hidden")
                && row.cause == DenialCause::FolderWithheld
                && row.folder == index(2))
    );
    folders[1].available = true;
    let permitted = AvailabilitySnapshot::project(2, &folders, overlap, &observed.ambiguous);
    assert!(permitted.permits(&path("hidden/file.md")));
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! File values and the platform decision.
use super::*;

#[test]
fn only_named_local_file_systems_are_reliable() {
    let windows = |name: &str, fixed, remote| FileSystem::Windows {
        name: name.into(),
        fixed,
        remote,
    };
    let cases = [
        (windows("NTFS", true, false), true),
        (windows("ReFS", true, false), true),
        (windows("ntfs", true, false), true),
        // A share or a mapped drive, also one that reports NTFS.
        (windows("NTFS", true, true), false),
        // NTFS on a removable or unresolved volume.
        (windows("NTFS", false, false), false),
        (windows("FAT32", true, false), false),
        (windows("exFAT", true, false), false),
        (windows("UDF", true, false), false),
        (windows("9P", false, true), false),
        (FileSystem::Linux { magic: 0xEF53 }, true),
        (FileSystem::Linux { magic: 0x5846_5342 }, true),
        (FileSystem::Linux { magic: 0x9123_683E }, true),
        (FileSystem::Linux { magic: 0x0102_1994 }, true),
        (FileSystem::Linux { magic: 0xF2F5_2010 }, true),
        (FileSystem::Linux { magic: 0x2FC1_2FC1 }, true),
        // NFS, SMB2, CIFS, FUSE, 9P (WSL drives), overlayfs, FAT, exFAT, ntfs3.
        (FileSystem::Linux { magic: 0x6969 }, false),
        (FileSystem::Linux { magic: 0xFE53_4D42 }, false),
        (FileSystem::Linux { magic: 0xFF53_4D42 }, false),
        (FileSystem::Linux { magic: 0x6573_5546 }, false),
        (FileSystem::Linux { magic: 0x0102_1997 }, false),
        (FileSystem::Linux { magic: 0x794C_7630 }, false),
        (FileSystem::Linux { magic: 0x4D44 }, false),
        (FileSystem::Linux { magic: 0x2011_BAB0 }, false),
        (FileSystem::Linux { magic: 0x7366_746E }, false),
        (
            FileSystem::MacOs {
                name: "apfs".into(),
                local: true,
            },
            true,
        ),
        (
            FileSystem::MacOs {
                name: "hfs".into(),
                local: true,
            },
            true,
        ),
        (
            FileSystem::MacOs {
                name: "apfs".into(),
                local: false,
            },
            false,
        ),
        (
            FileSystem::MacOs {
                name: "smbfs".into(),
                local: false,
            },
            false,
        ),
        (
            FileSystem::MacOs {
                name: "msdos".into(),
                local: true,
            },
            false,
        ),
        (
            FileSystem::MacOs {
                name: "exfat".into(),
                local: true,
            },
            false,
        ),
        (
            FileSystem::MacOs {
                name: "macfuse".into(),
                local: true,
            },
            false,
        ),
    ];
    for (system, expected) in cases {
        assert_eq!(reliable(&system), expected, "{system:?}");
    }
}

#[test]
fn identity_bytes_are_fixed() {
    let mut expected = vec![0, 0, 0, 0, 0, 0, 0, 1];
    expected.extend([0; 15]);
    expected.push(2);
    assert_eq!(identity(1, 2).to_vec(), expected);
    assert_ne!(identity(1, 2), identity(2, 1));
}

#[test]
fn windows_times_become_unix_nanoseconds_and_zero_is_no_time() {
    assert_eq!(windows_ns(116_444_736_000_000_000), Some(0));
    assert_eq!(windows_ns(116_444_736_000_000_001), Some(100));
    assert_eq!(windows_ns(116_444_735_999_999_999), Some(-100));
    assert_eq!(windows_ns(0), None);
    assert_eq!(windows_ns(i64::MAX), None, "beyond the range of i64");
}

#[test]
fn the_device_is_read_from_the_native_path() {
    assert_eq!(
        nt_device(r"\Device\HarddiskVolume3\code\a.rs"),
        Some(r"\Device\HarddiskVolume3")
    );
    assert_eq!(
        nt_device(r"\Device\Mup\server\share\a.rs"),
        Some(r"\Device\Mup")
    );
    assert_eq!(nt_device(r"\Device\Mup"), Some(r"\Device\Mup"));
    assert_eq!(nt_device(r"\??\C:\a.rs"), None);
    assert_eq!(nt_device(r"\Device\\a"), None);
    assert_eq!(nt_device(r"C:\a.rs"), None);
}

/// The mount answers are those of `GetDriveTypeW`: 2 removable, 3 fixed,
/// 4 remote, 5 CD-ROM, 6 RAM disk; 0 and 1 mean Windows could not tell.
#[test]
fn only_a_resolved_fixed_mount_of_the_same_volume_is_fixed() {
    let serial = 0x1234_5678;
    assert!(fixed_volume(false, Some((3, serial)), serial), "NTFS on C:");
    for (remote, mount, case) in [
        (false, None, "the mount root or its query failed"),
        (false, Some((2, serial)), "a removable drive"),
        (false, Some((4, serial)), "a remote drive"),
        (false, Some((5, serial)), "a CD-ROM"),
        (false, Some((6, serial)), "a RAM disk"),
        (false, Some((0, serial)), "an unknown drive type"),
        (false, Some((1, serial)), "no root directory"),
        (
            false,
            Some((3, 0x8765_4321)),
            "the path now leads to another volume",
        ),
        (true, Some((3, serial)), "reached through the redirector"),
    ] {
        assert!(!fixed_volume(remote, mount, serial), "{case}");
    }
}

/// Reads `name` from the environment of a native fixture run.
fn fixture(name: &str) -> std::path::PathBuf {
    std::env::var_os(name)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| panic!("set {name} to run this native fixture"))
}

/// A same-size edit whose modified time is put back, a replacement under a
/// held handle and the final path's identity, on a folder of a volume that the
/// operator names as reliable: NTFS or ReFS on a fixed disk on Windows, ext4,
/// XFS, Btrfs, tmpfs, F2FS or ZFS on Linux, APFS or HFS+ on macOS.
#[test]
#[ignore = "native fixture: set AIRK_FILE_VALUES_RELIABLE_DIR"]
fn a_reliable_volume_reports_every_change() -> io::Result<()> {
    let owner = tempfile::tempdir_in(fixture("AIRK_FILE_VALUES_RELIABLE_DIR"))?;
    let path = owner.path().join("a.txt");
    std::fs::write(&path, b"one")?;
    let mut observer = Observer::default();
    let held = File::open(&path)?;
    let Observation::Reliable(first) = observer.file(&held)? else {
        panic!("the fixture volume is not reliable");
    };
    assert_eq!(first.size, 3);
    assert_eq!(
        observer.file(&held)?,
        Observation::Reliable(first),
        "reading values changes none"
    );

    std::fs::write(&path, b"two")?;
    File::options().write(true).open(&path)?.set_modified(
        std::time::UNIX_EPOCH
            + std::time::Duration::from_nanos(
                u64::try_from(first.modified_ns).expect("a time after 1970"),
            ),
    )?;
    let Observation::Reliable(edited) = observer.file(&File::open(&path)?)? else {
        panic!("unreliable after an edit");
    };
    assert_eq!(
        (edited.size, edited.modified_ns, edited.identity),
        (first.size, first.modified_ns, first.identity),
        "the edit kept the size, the modified time and the file"
    );
    assert_ne!(edited.changed_ns, first.changed_ns, "the change time moved");

    let other = owner.path().join("b.txt");
    std::fs::write(&other, b"two")?;
    std::fs::rename(&other, &path)?;
    let Observation::Reliable(replaced) = observer.file(&File::open(&path)?)? else {
        panic!("unreliable after a replacement");
    };
    assert_ne!(
        replaced.identity, first.identity,
        "the final path names another file"
    );
    let Observation::Reliable(still) = observer.file(&held)? else {
        panic!("the held handle became unreliable");
    };
    assert_eq!(
        still.identity, first.identity,
        "the held handle keeps its file"
    );
    Ok(())
}

/// A folder on a volume that the operator names as unreliable, such as a FAT
/// or exFAT drive, a removable disk, a share or a WSL drive: the file is open
/// and readable, but no values are trusted.
#[test]
#[ignore = "native fixture: set AIRK_FILE_VALUES_UNRELIABLE_DIR"]
fn an_unreliable_volume_reports_no_values() -> io::Result<()> {
    let owner = tempfile::tempdir_in(fixture("AIRK_FILE_VALUES_UNRELIABLE_DIR"))?;
    let path = owner.path().join("a.txt");
    std::fs::write(&path, b"one")?;
    assert_eq!(
        Observer::default().file(&File::open(&path)?)?,
        Observation::Unreliable
    );
    Ok(())
}

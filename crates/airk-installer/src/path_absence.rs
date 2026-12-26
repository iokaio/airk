// SPDX-License-Identifier: Apache-2.0
//! Single Rust owner for deciding whether a previously installed AIRK path is
//! provably missing on a connected, mounted, readable drive or parent folder
//! (Decision 198 / F3).
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathProbe {
    DefinitelyMissing,
    Present,
    DriveDisconnected { drive: String },
    Unreadable { detail: String },
}

/// Returns the removable-volume mount root if `path` lies under a conventional
/// Linux or macOS removable mount prefix:
/// - `/mnt/<vol>/...`
/// - `/media/<user>/<vol>/...`
/// - `/run/media/<user>/<vol>/...`
/// - `/Volumes/<vol>/...`
pub fn unix_removable_mount_root(path: &Path) -> Option<PathBuf> {
    let text = path.to_str()?;
    if !text.starts_with('/') || text.contains('\0') || text.contains('\n') || text.contains("//") {
        return None;
    }
    let parts: Vec<&str> = text.split('/').skip(1).collect();
    if parts.contains(&"..") {
        return None;
    }
    match parts.as_slice() {
        ["mnt", vol, ..] if !vol.is_empty() => Some(PathBuf::from(format!("/mnt/{vol}"))),
        ["media", user, vol, ..] if !user.is_empty() && !vol.is_empty() => {
            Some(PathBuf::from(format!("/media/{user}/{vol}")))
        }
        ["run", "media", user, vol, ..] if !user.is_empty() && !vol.is_empty() => {
            Some(PathBuf::from(format!("/run/media/{user}/{vol}")))
        }
        ["Volumes", vol, ..] if !vol.is_empty() => Some(PathBuf::from(format!("/Volumes/{vol}"))),
        _ => None,
    }
}

/// Prove that `mount` is an active, readable mount point right now: both
/// `mount` and its parent are real non-symlink directories, their device IDs
/// differ (`stat(mount).dev() != stat(parent).dev()`), and `mount` can be
/// listed. An empty leftover directory left behind after an unmount shares its
/// parent's device ID and therefore returns `false`.
#[cfg(unix)]
pub fn is_mounted_directory(mount: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Some(parent) = mount.parent() else {
        return false;
    };
    let Ok(mount_meta) = fs::symlink_metadata(mount) else {
        return false;
    };
    if mount_meta.file_type().is_symlink() || !mount_meta.is_dir() {
        return false;
    }
    let Ok(parent_meta) = fs::symlink_metadata(parent) else {
        return false;
    };
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return false;
    }
    mount_meta.dev() != parent_meta.dev() && fs::read_dir(mount).is_ok()
}

#[cfg(not(unix))]
pub fn is_mounted_directory(_mount: &Path) -> bool {
    false
}

/// Classify a POSIX path with an injectable mount-root and mount-point check so
/// tests can exercise missing volumes, unmounted empty directories, and mounted
/// volumes without root privileges.
pub fn probe_unix_path_with(
    path: &Path,
    mount_root: Option<&Path>,
    is_mounted: impl Fn(&Path) -> bool,
) -> PathProbe {
    let Some(text) = path.to_str() else {
        return PathProbe::Unreadable {
            detail: "path is not valid UTF-8".into(),
        };
    };
    if !text.starts_with('/')
        || text.contains('\0')
        || text.contains('\n')
        || text.contains("//")
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return PathProbe::Unreadable {
            detail: "path is not a clean absolute POSIX path".into(),
        };
    }
    if let Some(mount) = mount_root
        && !is_mounted(mount)
    {
        return PathProbe::DriveDisconnected {
            drive: mount.display().to_string(),
        };
    }
    match fs::symlink_metadata(path) {
        Ok(_) => return PathProbe::Present,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return PathProbe::Unreadable {
                detail: error.to_string(),
            };
        }
    }
    for ancestor in path.ancestors().skip(1) {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return PathProbe::Unreadable {
                        detail: format!("parent {} is a symbolic link", ancestor.display()),
                    };
                }
                if !meta.is_dir() {
                    return PathProbe::Unreadable {
                        detail: format!("parent {} is not a directory", ancestor.display()),
                    };
                }
                if let Err(error) = fs::read_dir(ancestor) {
                    return PathProbe::Unreadable {
                        detail: error.to_string(),
                    };
                }
                return PathProbe::DefinitelyMissing;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return PathProbe::Unreadable {
                    detail: error.to_string(),
                };
            }
        }
    }
    PathProbe::Unreadable {
        detail: "no readable parent folder was found".into(),
    }
}

pub fn probe_unix_path(path: &Path) -> PathProbe {
    let mount = unix_removable_mount_root(path);
    probe_unix_path_with(path, mount.as_deref(), is_mounted_directory)
}

#[cfg(windows)]
fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn is_disconnected_error(code: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        ERROR_BAD_NETPATH, ERROR_DEV_NOT_EXIST, ERROR_DEVICE_NOT_CONNECTED, ERROR_INVALID_DRIVE,
        ERROR_NO_SUCH_DEVICE, ERROR_NOT_READY,
    };
    matches!(
        code,
        ERROR_INVALID_DRIVE
            | ERROR_NOT_READY
            | ERROR_BAD_NETPATH
            | ERROR_DEV_NOT_EXIST
            | ERROR_NO_SUCH_DEVICE
            | ERROR_DEVICE_NOT_CONNECTED
    )
}

#[cfg(windows)]
pub fn probe_windows_path(path: &Path) -> PathProbe {
    use std::path::Prefix;
    use windows_sys::Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError,
        },
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW,
            GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
        },
    };

    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return PathProbe::Unreadable {
            detail: "path is not on a local drive".into(),
        };
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return PathProbe::Unreadable {
            detail: "path is not on a local drive".into(),
        };
    };
    let drive = format!("{}:", letter as char);
    let drive_root = format!("{drive}\\");
    let wide_drive = wide_null(&drive_root);
    // SAFETY: NUL-terminated UTF-16 drive root.
    let drive_type = unsafe { GetDriveTypeW(wide_drive.as_ptr()) };
    if drive_type <= 1 {
        return PathProbe::DriveDisconnected { drive };
    }
    // SAFETY: NUL-terminated UTF-16 drive root.
    let root_attrs = unsafe { GetFileAttributesW(wide_drive.as_ptr()) };
    if root_attrs == INVALID_FILE_ATTRIBUTES {
        // SAFETY: reads thread-local last error immediately after failed Win32 call.
        let code = unsafe { GetLastError() };
        if code == ERROR_FILE_NOT_FOUND
            || code == ERROR_PATH_NOT_FOUND
            || is_disconnected_error(code)
        {
            return PathProbe::DriveDisconnected { drive };
        }
        return PathProbe::Unreadable {
            detail: std::io::Error::from_raw_os_error(code as i32).to_string(),
        };
    }

    let wide_path = wide_null(&path.to_string_lossy());
    // SAFETY: NUL-terminated UTF-16 path.
    let attrs = unsafe { GetFileAttributesW(wide_path.as_ptr()) };
    if attrs != INVALID_FILE_ATTRIBUTES {
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return PathProbe::Unreadable {
                detail: "path is a symbolic link or reparse point".into(),
            };
        }
        return PathProbe::Present;
    }
    // SAFETY: reads thread-local last error immediately after failed Win32 call.
    let code = unsafe { GetLastError() };
    if is_disconnected_error(code) {
        return PathProbe::DriveDisconnected { drive };
    }
    if code != ERROR_FILE_NOT_FOUND && code != ERROR_PATH_NOT_FOUND {
        return PathProbe::Unreadable {
            detail: std::io::Error::from_raw_os_error(code as i32).to_string(),
        };
    }
    // Confirm the nearest existing ancestor is a readable real directory (not a reparse point or ACL-denied).
    for ancestor in path.ancestors().skip(1) {
        let wide_ancestor = wide_null(&ancestor.to_string_lossy());
        // SAFETY: NUL-terminated UTF-16 ancestor path.
        let anc_attrs = unsafe { GetFileAttributesW(wide_ancestor.as_ptr()) };
        if anc_attrs == INVALID_FILE_ATTRIBUTES {
            // SAFETY: reads thread-local last error immediately after failed Win32 call.
            let anc_code = unsafe { GetLastError() };
            if anc_code == ERROR_FILE_NOT_FOUND || anc_code == ERROR_PATH_NOT_FOUND {
                continue;
            }
            if is_disconnected_error(anc_code) {
                return PathProbe::DriveDisconnected { drive };
            }
            return PathProbe::Unreadable {
                detail: std::io::Error::from_raw_os_error(anc_code as i32).to_string(),
            };
        }
        if anc_attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return PathProbe::Unreadable {
                detail: format!(
                    "parent {} is a symbolic link or junction",
                    ancestor.display()
                ),
            };
        }
        if anc_attrs & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return PathProbe::Unreadable {
                detail: format!("parent {} is not a directory", ancestor.display()),
            };
        }
        if let Err(error) = fs::read_dir(ancestor) {
            if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
                return PathProbe::Unreadable {
                    detail: error.to_string(),
                };
            }
            return PathProbe::Unreadable {
                detail: error.to_string(),
            };
        }
        return PathProbe::DefinitelyMissing;
    }
    PathProbe::Unreadable {
        detail: "no readable parent folder was found".into(),
    }
}

/// Probe any path on the current platform (plus POSIX mount-prefix paths when
/// exercising Linux fixtures on Windows).
pub fn probe_path(path: &Path) -> PathProbe {
    #[cfg(windows)]
    {
        if path.to_str().is_some_and(|text| text.starts_with('/')) {
            return probe_unix_path(path);
        }
        probe_windows_path(path)
    }
    #[cfg(not(windows))]
    {
        probe_unix_path(path)
    }
}

/// True only when `path` is confirmed absent on a connected, mounted, readable
/// drive/volume and readable plain parent directory.
pub fn path_definitely_missing_on_connected_parent(path: &Path) -> bool {
    probe_path(path) == PathProbe::DefinitelyMissing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_removable_mount_root_identifies_all_four_prefixes() {
        assert_eq!(
            unix_removable_mount_root(Path::new("/mnt/usb/airk/bin/airk")),
            Some(PathBuf::from("/mnt/usb"))
        );
        assert_eq!(
            unix_removable_mount_root(Path::new("/media/alice/usb/airk/bin/airk")),
            Some(PathBuf::from("/media/alice/usb"))
        );
        assert_eq!(
            unix_removable_mount_root(Path::new("/run/media/alice/usb/airk/bin/airk")),
            Some(PathBuf::from("/run/media/alice/usb"))
        );
        assert_eq!(
            unix_removable_mount_root(Path::new("/Volumes/ExtDisk/AIRK.app/Contents/MacOS/airk")),
            Some(PathBuf::from("/Volumes/ExtDisk"))
        );
        assert_eq!(
            unix_removable_mount_root(Path::new("/home/alice/.local/lib/airk-service/bin/airk")),
            None
        );
        assert_eq!(
            unix_removable_mount_root(Path::new("/mnt/usb/../../tmp/bin/airk")),
            None
        );
    }

    #[test]
    fn unplugged_unix_removable_volumes_are_disconnected_never_definitely_missing() {
        for (path, expected_mount) in [
            (
                "/mnt/airk-unplugged-vol/old/bin/airk",
                "/mnt/airk-unplugged-vol",
            ),
            (
                "/media/alice/airk-unplugged-vol/old/bin/airk",
                "/media/alice/airk-unplugged-vol",
            ),
            (
                "/run/media/alice/airk-unplugged-vol/old/bin/airk",
                "/run/media/alice/airk-unplugged-vol",
            ),
            (
                "/Volumes/AirkUnpluggedVol/AIRK.app/Contents/MacOS/airk",
                "/Volumes/AirkUnpluggedVol",
            ),
        ] {
            assert_eq!(
                probe_unix_path(Path::new(path)),
                PathProbe::DriveDisconnected {
                    drive: expected_mount.into(),
                },
                "{path}"
            );
            assert!(!path_definitely_missing_on_connected_parent(Path::new(
                path
            )));
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_empty_unmounted_directory_is_not_a_mountpoint_while_mounted_volume_allows_missing_check()
     {
        let temp = airk_host::test_support::tempdir().unwrap();
        let fake_mount = temp.path().join("usb-mount");
        fs::create_dir(&fake_mount).unwrap();
        // Same filesystem as parent -> dev == parent.dev -> NOT a mountpoint!
        assert!(!is_mounted_directory(&fake_mount));

        let missing_inside = fake_mount.join("airk/bin/airk");
        // Missing mount dir -> disconnected.
        let absent_mount = temp.path().join("absent-mount");
        assert_eq!(
            probe_unix_path_with(
                &absent_mount.join("airk/bin/airk"),
                Some(&absent_mount),
                is_mounted_directory,
            ),
            PathProbe::DriveDisconnected {
                drive: absent_mount.display().to_string(),
            }
        );
        // Existing empty unmounted dir -> STILL disconnected under real dev check!
        assert_eq!(
            probe_unix_path_with(&missing_inside, Some(&fake_mount), is_mounted_directory),
            PathProbe::DriveDisconnected {
                drive: fake_mount.display().to_string(),
            }
        );
        // When mounted (dev != parent.dev simulated via injectable seam) -> DefinitelyMissing!
        assert_eq!(
            probe_unix_path_with(&missing_inside, Some(&fake_mount), |m| m == fake_mount),
            PathProbe::DefinitelyMissing
        );
        // Real Linux mountpoint (/proc) has a distinct device ID from /.
        if Path::new("/proc").is_dir() {
            assert!(is_mounted_directory(Path::new("/proc")));
        }
    }

    #[cfg(windows)]
    #[test]
    fn real_windows_path_probe_distinguishes_missing_present_and_disconnected_drive() {
        let temp = airk_host::test_support::tempdir().unwrap();
        assert_eq!(probe_windows_path(temp.path()), PathProbe::Present);
        let canonical = temp.path().canonicalize().unwrap();
        assert_eq!(probe_windows_path(&canonical), PathProbe::Present);
        assert_eq!(
            probe_windows_path(&canonical.join("deleted-program")),
            PathProbe::DefinitelyMissing
        );
        assert_eq!(
            probe_windows_path(&temp.path().join("deleted-program")),
            PathProbe::DefinitelyMissing
        );
        let unused = ('A'..='Z').rev().find(|&letter| {
            let root = format!("{letter}:\\");
            let wide = wide_null(&root);
            // SAFETY: NUL-terminated UTF-16 drive root path.
            let kind =
                unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) };
            kind == 1
        });
        if let Some(letter) = unused {
            let missing_drive_path = PathBuf::from(format!("{letter}:\\AIRK\\program"));
            assert_eq!(
                probe_windows_path(&missing_drive_path),
                PathProbe::DriveDisconnected {
                    drive: format!("{letter}:"),
                }
            );
            assert!(!path_definitely_missing_on_connected_parent(
                &missing_drive_path
            ));
        }
    }
}

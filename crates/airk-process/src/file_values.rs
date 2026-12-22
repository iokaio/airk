// SPDX-License-Identifier: Apache-2.0
//! Size, modified time, change time and native identity of one regular file,
//! read without its content, and whether its file system supplies all four
//! reliably. [`reliable`] is the only place that decides the latter; it never
//! guesses. A file system that it does not name, or that it cannot recognize,
//! is unreliable, and an automatic check then reads the file.
//!
//! Sources by system:
//! - Windows: `FILE_BASIC_INFO` gives the last write and change times in units
//!   of 100 ns, `FILE_STANDARD_INFO` the size and `FILE_ID_INFO` the volume
//!   serial number and the 128-bit file ID. NTFS and ReFS maintain the change
//!   time and keep a file ID while the file exists, whether or not a change
//!   journal is active, so the journal is not evidence AIRK needs. The file's
//!   own volume must be local and fixed: the mount root of its final path
//!   (`GetVolumePathNameW`, so a volume mounted in a folder counts on its own)
//!   names the same volume as the handle and `GetDriveTypeW` says
//!   `DRIVE_FIXED`, and the handle is not reached through the network
//!   redirector (`\Device\Mup`), which serves SMB shares, mapped drives and
//!   `\\wsl$`. FAT, exFAT, UDF, every other name, removable and unresolved
//!   volumes, and any query that fails are unreliable.
//! - Linux: `stat` gives the size, `st_mtime`, `st_ctime`, the device and the
//!   inode number. The kernel sets `st_ctime` on every change of content or
//!   metadata, and no program can set it. `statfs` names the file system by
//!   its magic number: ext2, ext3 and ext4, XFS, Btrfs, tmpfs, F2FS and ZFS are
//!   reliable. NFS, SMB and CIFS, FUSE, 9P (the Windows drives in WSL),
//!   overlayfs, FAT and exFAT, NTFS drivers and every other one are not.
//! - macOS: the same `stat` fields. `statfs` gives the name; local APFS and HFS+
//!   are reliable, everything else is not, including SMB, NFS, AFP, WebDAV,
//!   FAT, exFAT and FUSE.
//!
//! Limits: a program that writes a file and then sets its modified time, size
//! and, on Windows, its change time back is not noticed. Linux reuses inode
//! numbers, so a file deleted and recreated under the same name with the same
//! size and times looks the same; its change time differs unless both
//! happened within one timestamp granule, which the caller's margin covers.
//! HFS+ and ext file systems with small inodes keep one-second timestamps.
use std::{fs::File, io};

/// Bytes of [`FileValues::identity`]: the volume or device number (8, big
/// endian), then the file ID or inode number (16, big endian).
pub const IDENTITY_BYTES: usize = 24;

/// The four values of one regular file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileValues {
    pub size: u64,
    /// Nanoseconds since the Unix epoch; negative before it.
    pub modified_ns: i64,
    /// The time of the last change of content or metadata, as above.
    pub changed_ns: i64,
    pub identity: [u8; IDENTITY_BYTES],
}

/// What one read of a file's values found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    Reliable(FileValues),
    /// The file system, or this file, cannot supply all four values reliably,
    /// or the path names no regular file.
    Unreliable,
}

/// What a file system says about itself, as the platform decision needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileSystem {
    Windows {
        /// The name from `GetVolumeInformationByHandleW`, such as `NTFS`.
        name: String,
        /// The handle's volume is the one mounted at the mount root of its
        /// final path, and that root is `DRIVE_FIXED`.
        fixed: bool,
        /// The file was reached through the network redirector.
        remote: bool,
    },
    /// `statfs.f_type`.
    Linux { magic: u32 },
    MacOs {
        /// `statfs.f_fstypename`, such as `apfs`.
        name: String,
        /// `MNT_LOCAL` is set.
        local: bool,
    },
}

const EXT_MAGIC: u32 = 0xEF53;
const XFS_MAGIC: u32 = 0x5846_5342;
const BTRFS_MAGIC: u32 = 0x9123_683E;
const TMPFS_MAGIC: u32 = 0x0102_1994;
const F2FS_MAGIC: u32 = 0xF2F5_2010;
const ZFS_MAGIC: u32 = 0x2FC1_2FC1;

/// Whether the file system supplies the size, modified time, change time and
/// file identity reliably. This is the platform decision; see the module text.
pub fn reliable(system: &FileSystem) -> bool {
    match system {
        FileSystem::Windows {
            name,
            fixed,
            remote,
        } => {
            !remote
                && *fixed
                && (name.eq_ignore_ascii_case("NTFS") || name.eq_ignore_ascii_case("ReFS"))
        }
        FileSystem::Linux { magic } => matches!(
            *magic,
            EXT_MAGIC | XFS_MAGIC | BTRFS_MAGIC | TMPFS_MAGIC | F2FS_MAGIC | ZFS_MAGIC
        ),
        FileSystem::MacOs { name, local } => *local && matches!(name.as_str(), "apfs" | "hfs"),
    }
}

/// `GetDriveTypeW`'s answer for a local fixed disk.
#[cfg_attr(not(windows), allow(dead_code))]
const DRIVE_FIXED: u32 = 3;

/// Whether a Windows file lies on a local fixed volume. `mount` is the drive
/// type and volume serial of the mount root of the file's final path, `None`
/// when Windows could not resolve it; `handle_serial` is the serial of the
/// volume that the open handle is on. The mount must name that same volume,
/// so a path that leads elsewhere by now proves nothing.
#[cfg_attr(not(windows), allow(dead_code))]
fn fixed_volume(remote: bool, mount: Option<(u32, u32)>, handle_serial: u32) -> bool {
    !remote
        && mount.is_some_and(|(drive_type, serial)| {
            drive_type == DRIVE_FIXED && serial == handle_serial
        })
}

/// Unambiguous identity bytes of one file.
pub fn identity(volume: u64, file: u128) -> [u8; IDENTITY_BYTES] {
    let mut bytes = [0; IDENTITY_BYTES];
    bytes[..8].copy_from_slice(&volume.to_be_bytes());
    bytes[8..].copy_from_slice(&file.to_be_bytes());
    bytes
}

/// Reads values from open files and remembers the verdict for each file
/// system it met, so that a large folder asks each one once. One observer
/// serves one scan. The values and the verdict both come from the same open
/// handle, so they describe the same object and the volume it is on.
#[derive(Debug, Default)]
pub struct Observer {
    #[cfg(windows)]
    systems: std::collections::BTreeMap<String, bool>,
    #[cfg(unix)]
    systems: std::collections::BTreeMap<u64, bool>,
}

impl Observer {
    /// The values of an already opened file.
    pub fn file(&mut self, file: &File) -> io::Result<Observation> {
        platform::file(self, file)
    }
}

/// Nanoseconds since the Unix epoch from seconds and nanoseconds, if they fit.
#[cfg(unix)]
fn unix_ns(seconds: i64, nanoseconds: i64) -> Option<i64> {
    seconds.checked_mul(1_000_000_000)?.checked_add(nanoseconds)
}

/// Nanoseconds since the Unix epoch from a Windows time, which counts 100 ns
/// since 1601. Zero means that the file system keeps no such time.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_ns(time: i64) -> Option<i64> {
    const UNIX_EPOCH: i64 = 116_444_736_000_000_000;
    if time == 0 {
        return None;
    }
    time.checked_sub(UNIX_EPOCH)?.checked_mul(100)
}

/// The device of a native NT path such as `\Device\HarddiskVolume3\a\b`:
/// `\Device\HarddiskVolume3`. `None` if the path is not of that form.
#[cfg_attr(not(windows), allow(dead_code))]
fn nt_device(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(r"\Device\")?;
    let end = rest.find('\\').unwrap_or(rest.len());
    (end > 0).then(|| &path[..r"\Device\".len() + end])
}

#[cfg(unix)]
mod platform {
    use super::{FileSystem, FileValues, Observation, Observer, identity, reliable, unix_ns};
    use std::{fs::File, io, os::unix::fs::MetadataExt};

    /// `fstat` and `fstatfs` of one descriptor: one object and its mount.
    pub(super) fn file(observer: &mut Observer, file: &File) -> io::Result<Observation> {
        let metadata = file.metadata()?;
        if !metadata.file_type().is_file() {
            return Ok(Observation::Unreliable);
        }
        let trusted = match observer.systems.get(&metadata.dev()) {
            Some(trusted) => *trusted,
            None => {
                let trusted = system_of_file(file)?.as_ref().is_some_and(reliable);
                observer.systems.insert(metadata.dev(), trusted);
                trusted
            }
        };
        let (Some(modified_ns), Some(changed_ns)) = (
            unix_ns(metadata.mtime(), metadata.mtime_nsec()),
            unix_ns(metadata.ctime(), metadata.ctime_nsec()),
        ) else {
            return Ok(Observation::Unreliable);
        };
        if !trusted || metadata.ino() == 0 {
            return Ok(Observation::Unreliable);
        }
        Ok(Observation::Reliable(FileValues {
            size: metadata.len(),
            modified_ns,
            changed_ns,
            identity: identity(metadata.dev(), u128::from(metadata.ino())),
        }))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn system_of_file(file: &File) -> io::Result<Option<FileSystem>> {
        use std::os::fd::AsRawFd;
        let mut status = std::mem::MaybeUninit::<libc::statfs>::zeroed();
        // SAFETY: an open descriptor and a buffer of the right type and size.
        if unsafe { libc::fstatfs(file.as_raw_fd(), status.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fstatfs filled the buffer.
        let status = unsafe { status.assume_init() };
        Ok(Some(system(&status)))
    }

    /// Every magic number fits in 32 bits; the field's type varies by target.
    #[cfg(target_os = "linux")]
    #[allow(clippy::unnecessary_cast)]
    fn system(status: &libc::statfs) -> FileSystem {
        FileSystem::Linux {
            magic: status.f_type as u32,
        }
    }

    #[cfg(target_os = "macos")]
    fn system(status: &libc::statfs) -> FileSystem {
        let name = status
            .f_fstypename
            .iter()
            .take_while(|byte| **byte != 0)
            .map(|byte| *byte as u8 as char)
            .collect();
        FileSystem::MacOs {
            name,
            local: status.f_flags & libc::MNT_LOCAL as u32 != 0,
        }
    }

    /// No other Unix is named, so none is reliable.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn system_of_file(_: &File) -> io::Result<Option<FileSystem>> {
        Ok(None)
    }
}

#[cfg(windows)]
mod platform {
    use super::{FileSystem, FileValues, Observation, Observer, identity, nt_device, reliable};
    use crate::directory::ObjectIdentity;
    use std::{fs::File, io, os::windows::io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_INFO_BY_HANDLE_CLASS,
        FILE_STANDARD_INFO, FileBasicInfo, FileStandardInfo, GetDriveTypeW,
        GetFileInformationByHandleEx, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW,
        GetVolumeInformationW, GetVolumePathNameW, VOLUME_NAME_DOS, VOLUME_NAME_NT,
    };

    pub(super) fn file(observer: &mut Observer, file: &File) -> io::Result<Observation> {
        let basic: FILE_BASIC_INFO = query(file, FileBasicInfo)?;
        let standard: FILE_STANDARD_INFO = query(file, FileStandardInfo)?;
        if basic.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || standard.Directory {
            return Ok(Observation::Unreliable);
        }
        let (volume, file_id) = match crate::directory::identity(file) {
            Ok(ObjectIdentity::Windows {
                volume_serial,
                file_id,
            }) => (volume_serial, u128::from_le_bytes(file_id)),
            Ok(ObjectIdentity::Unix { .. }) => return Ok(Observation::Unreliable),
            Err(error) if crate::root_identity::unsupported_query(&error) => {
                return Ok(Observation::Unreliable);
            }
            Err(error) => return Err(error),
        };
        let device = match final_path(file, VOLUME_NAME_NT) {
            Ok(path) => path,
            // Replacing a directory entry can leave an open, readable file
            // without a name. Its handle still identifies it, but the missing
            // final path cannot prove a fixed local mount.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Observation::Unreliable);
            }
            Err(error) => return Err(error),
        };
        let Some(device) = nt_device(&device) else {
            return Ok(Observation::Unreliable);
        };
        let trusted = match observer.systems.get(device) {
            Some(trusted) => *trusted,
            None => {
                let remote = device.eq_ignore_ascii_case(r"\Device\Mup");
                let (name, serial) = volume_information(file)?;
                let mount = if remote { None } else { mount(file) };
                let trusted = reliable(&FileSystem::Windows {
                    name,
                    fixed: super::fixed_volume(remote, mount, serial),
                    remote,
                });
                observer.systems.insert(device.to_owned(), trusted);
                trusted
            }
        };
        let (Some(modified_ns), Some(changed_ns), Ok(size)) = (
            super::windows_ns(basic.LastWriteTime),
            super::windows_ns(basic.ChangeTime),
            u64::try_from(standard.EndOfFile),
        ) else {
            return Ok(Observation::Unreliable);
        };
        if !trusted || file_id == 0 {
            return Ok(Observation::Unreliable);
        }
        Ok(Observation::Reliable(FileValues {
            size,
            modified_ns,
            changed_ns,
            identity: identity(volume, file_id),
        }))
    }

    fn query<T>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS) -> io::Result<T> {
        let mut value = std::mem::MaybeUninit::<T>::zeroed();
        // SAFETY: an open handle and a writable buffer of exactly this class's size.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                class,
                value.as_mut_ptr().cast(),
                u32::try_from(std::mem::size_of::<T>()).map_err(io::Error::other)?,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call succeeded and filled the buffer.
        Ok(unsafe { value.assume_init() })
    }

    /// The handle's final path, zero-terminated: `VOLUME_NAME_NT` gives
    /// `\Device\HarddiskVolume3\a\b.rs`, `VOLUME_NAME_DOS` `\\?\C:\a\b.rs`.
    fn final_path_units(file: &File, kind: u32) -> io::Result<Vec<u16>> {
        let mut buffer = vec![0u16; 512];
        loop {
            // SAFETY: an open handle and a writable buffer of the given length.
            let written = unsafe {
                GetFinalPathNameByHandleW(
                    file.as_raw_handle(),
                    buffer.as_mut_ptr(),
                    u32::try_from(buffer.len()).map_err(io::Error::other)?,
                    kind,
                )
            } as usize;
            if written == 0 {
                return Err(io::Error::last_os_error());
            }
            if written < buffer.len() {
                buffer.truncate(written);
                buffer.push(0);
                return Ok(buffer);
            }
            if written > 32_768 {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            buffer.resize(written + 1, 0);
        }
    }

    pub(super) fn final_path(file: &File, kind: u32) -> io::Result<String> {
        let units = final_path_units(file, kind)?;
        String::from_utf16(&units[..units.len() - 1]).map_err(io::Error::other)
    }

    /// The drive type and volume serial of the mount root of the handle's
    /// final path, the folder or drive where its volume is mounted. `None` if
    /// Windows cannot say.
    fn mount(file: &File) -> Option<(u32, u32)> {
        let name = final_path_units(file, VOLUME_NAME_DOS).ok()?;
        let mut root = vec![0u16; name.len() + 1];
        let length = u32::try_from(root.len()).ok()?;
        // SAFETY: `name` is zero-terminated and only read; `root` is a local
        // buffer of `length` units that the call writes at most.
        if unsafe { GetVolumePathNameW(name.as_ptr(), root.as_mut_ptr(), length) } == 0 {
            return None;
        }
        let end = root.iter().position(|unit| *unit == 0)?;
        if end == 0 {
            return None;
        }
        root.truncate(end + 1);
        let mut serial = 0u32;
        // SAFETY: `root` is zero-terminated; the serial is writable and every
        // other output is null.
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                std::ptr::null_mut(),
                0,
                &mut serial,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        if ok == 0 {
            return None;
        }
        // SAFETY: `root` is zero-terminated and only read.
        Some((unsafe { GetDriveTypeW(root.as_ptr()) }, serial))
    }

    /// The file system's name and the volume serial, from the handle.
    fn volume_information(file: &File) -> io::Result<(String, u32)> {
        let mut name = [0u16; 64];
        let mut serial = 0u32;
        // SAFETY: an open handle; every buffer is writable for the stated length,
        // and the unused outputs are null.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                file.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                &mut serial,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                name.as_mut_ptr(),
                name.len() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let end = name
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(name.len());
        Ok((String::from_utf16_lossy(&name[..end]), serial))
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: Apache-2.0
//! The native identity of one source root: which directory object a path names,
//! not only which path. [`RootIdentity::of`] reads it for a path, and
//! [`RootIdentity::of_opened`] reads the same values from a directory that the
//! caller holds open. [`RootIdentity::same`] is the only comparison.
//!
//! Limits by system:
//! - Windows: NTFS and ReFS give a 128-bit file ID that the volume does not
//!   reuse while the directory exists. A file system that does not support that
//!   query gives the 64-bit file index instead. FAT derives that index from the directory
//!   entry, so it can change without a replacement. NTFS can give a directory
//!   recreated under the same name the old creation time for a few seconds, so
//!   the file ID carries the decision.
//! - macOS: APFS never reuses an inode number, and records a creation time.
//! - Linux: ext4 reuses inode numbers, so the creation time matters. A kernel
//!   or file system without one reports `Unsupported`; a recreated directory
//!   with a reused inode number then looks the same. Device numbers of btrfs,
//!   overlay, NFS and device-mapper mounts can change when they are mounted
//!   again, which looks like a change.
//! - Every system: the path is compared exactly, so renaming only its case is a
//!   change. Each limit except inode reuse without a creation time errs towards
//!   "changed".
//!
//! Only a value that the system says it does not support is left out or
//! replaced. Any other failure to read one is an error.
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path, time::UNIX_EPOCH};

/// When the directory was created, or that the system does not record it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreationTime {
    /// Nanoseconds since the Unix epoch; negative before it.
    Known {
        unix_ns: i64,
    },
    Unsupported,
}

impl CreationTime {
    pub fn unix_ns(self) -> Option<i64> {
        match self {
            Self::Known { unix_ns } => Some(unix_ns),
            Self::Unsupported => None,
        }
    }
}

impl From<Option<i64>> for CreationTime {
    fn from(unix_ns: Option<i64>) -> Self {
        unix_ns.map_or(Self::Unsupported, |unix_ns| Self::Known { unix_ns })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootIdentity {
    /// The canonical path, in the system's own spelling.
    pub path: String,
    /// Windows volume serial number, or Unix device number.
    pub volume: u64,
    /// Windows file ID as a little-endian number, or Unix inode number.
    pub file: u128,
    pub created: CreationTime,
}

impl RootIdentity {
    /// Read the identity of an existing directory. It opens no file content. An
    /// error means the identity cannot be checked; it never means "unchanged".
    pub fn of(directory: &Path) -> Result<Self> {
        let canonical = directory.canonicalize()?;
        let native = native(&canonical)?;
        Self::new(&canonical, native)
    }

    /// The identity of a directory that the caller holds open, whatever its
    /// earlier path names by now. `canonical` is the path that the system gives
    /// for this handle, spelled as `canonicalize` does. On Windows the handle
    /// needs the right to read attributes.
    pub fn of_opened(directory: &fs::File, canonical: &Path) -> Result<Self> {
        Self::new(canonical, native_opened(directory)?)
    }

    fn new(canonical: &Path, (volume, file, metadata): Native) -> Result<Self> {
        ensure!(metadata.is_dir(), "source root is not a directory");
        ensure!(file != 0, "source root has no native file identity");
        let created = created(&metadata)?;
        Ok(Self {
            path: canonical
                .to_str()
                .context("source root path is not UTF-8")?
                .to_owned(),
            volume,
            file,
            created,
        })
    }

    /// Whether both name the same directory object at the same path. A creation
    /// time known on one side only counts as a change.
    pub fn same(&self, other: &Self) -> bool {
        self == other
    }

    /// Unambiguous bytes of every field, for a digest over one or more roots.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.path.len() + 41);
        bytes.extend((self.path.len() as u64).to_be_bytes());
        bytes.extend(self.path.as_bytes());
        bytes.extend(self.volume.to_be_bytes());
        bytes.extend(self.file.to_be_bytes());
        match self.created {
            CreationTime::Known { unix_ns } => {
                bytes.push(1);
                bytes.extend(unix_ns.to_be_bytes());
            }
            CreationTime::Unsupported => bytes.push(0),
        }
        bytes
    }
}

/// Which directory object this is, wherever it lies. An exclusion remembers its
/// folder by it (Decision 210). [`Self::is_still`] is the only comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderIdentity {
    /// Windows volume serial number, or Unix device number.
    pub volume: u64,
    pub file: u128,
    pub created: CreationTime,
}

impl FolderIdentity {
    /// The directory that `path` names now, or `None` if something else lies
    /// there. A link or junction is not followed as the last component.
    pub fn of(path: &Path) -> Result<Option<Self>> {
        Self::new(native(path)?)
    }

    /// The same values from a handle that the caller holds open.
    pub fn of_opened(directory: &fs::File) -> Result<Self> {
        Self::new(native_opened(directory)?)?.context("this is not a directory")
    }

    fn new((volume, file, metadata): Native) -> Result<Option<Self>> {
        if !metadata.is_dir() {
            return Ok(None);
        }
        ensure!(file != 0, "directory has no native file identity");
        Ok(Some(Self {
            volume,
            file,
            created: created(&metadata)?,
        }))
    }

    /// The volume and file numbers alone, from any open handle. This is one call,
    /// so it can be made for every folder on the way to every file.
    pub fn number_of(opened: &fs::File) -> Result<(u64, u128)> {
        number(opened)
    }

    /// Whether the system can tell this directory from a later one. Linux gives
    /// the number of a deleted directory to a new one, so only the creation time
    /// tells them apart there.
    pub fn lasts(&self) -> bool {
        !cfg!(target_os = "linux") || matches!(self.created, CreationTime::Known { .. })
    }

    /// Whether `found` is this directory. On Windows and the Mac the number
    /// decides, so a creation time that a program changed does not matter. An
    /// error means that it cannot be told; it never means "another directory".
    pub fn is_still(&self, found: &Self) -> Result<bool> {
        if (self.volume, self.file) != (found.volume, found.file) {
            return Ok(false);
        }
        if !cfg!(target_os = "linux") {
            return Ok(true);
        }
        ensure!(
            self.lasts() && found.lasts(),
            "the creation time of a remembered folder is not available"
        );
        Ok(self.created == found.created)
    }
}

fn created(metadata: &fs::Metadata) -> Result<CreationTime> {
    match metadata.created() {
        Ok(time) => Ok(CreationTime::Known {
            unix_ns: match time.duration_since(UNIX_EPOCH) {
                Ok(after) => i64::try_from(after.as_nanos())?,
                Err(before) => -i64::try_from(before.duration().as_nanos())?,
            },
        }),
        Err(error) if error.kind() == std::io::ErrorKind::Unsupported => {
            Ok(CreationTime::Unsupported)
        }
        Err(error) => Err(error).context("read the creation time of a directory"),
    }
}

/// The volume and file numbers, and what the system keeps beside them.
type Native = (u64, u128, fs::Metadata);

/// This does not open the directory.
#[cfg(unix)]
fn native(path: &Path) -> Result<Native> {
    Ok(numbered(fs::symlink_metadata(path)?))
}

#[cfg(unix)]
fn native_opened(directory: &fs::File) -> Result<Native> {
    Ok(numbered(directory.metadata()?))
}

#[cfg(unix)]
fn numbered(metadata: fs::Metadata) -> Native {
    use std::os::unix::fs::MetadataExt;
    (metadata.dev(), metadata.ino().into(), metadata)
}

#[cfg(windows)]
fn native(path: &Path) -> Result<Native> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    // No access is requested, so this never blocks a rename or deletion.
    let directory = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    native_opened(&directory)
}

#[cfg(windows)]
fn native_opened(directory: &fs::File) -> Result<Native> {
    let metadata = directory.metadata()?;
    let (volume, file) = number(directory)?;
    Ok((volume, file, metadata))
}

#[cfg(unix)]
fn number(opened: &fs::File) -> Result<(u64, u128)> {
    let (volume, file, _) = numbered(opened.metadata()?);
    Ok((volume, file))
}

#[cfg(windows)]
fn number(directory: &fs::File) -> Result<(u64, u128)> {
    use crate::directory::{ObjectIdentity, identity};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    match identity(directory) {
        Ok(ObjectIdentity::Windows {
            volume_serial,
            file_id,
        }) => return Ok((volume_serial, u128::from_le_bytes(file_id))),
        Err(error) if !unsupported_query(&error) => {
            return Err(error).context("read the native identity of a directory");
        }
        _ => {}
    }
    // A file system without 128-bit file IDs.
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the borrowed handle and the properly sized output outlive the call.
    if unsafe { GetFileInformationByHandle(directory.as_raw_handle(), &mut information) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok((
        u64::from(information.dwVolumeSerialNumber),
        (u128::from(information.nFileIndexHigh) << 32) | u128::from(information.nFileIndexLow),
    ))
}

/// Whether Windows says that the file system has no such query, rather than
/// that it failed. FAT drivers answer "invalid parameter".
#[cfg(windows)]
pub(crate) fn unsupported_query(error: &std::io::Error) -> bool {
    use windows_sys::Win32::Foundation::{
        ERROR_INVALID_FUNCTION, ERROR_INVALID_LEVEL, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
    };
    [
        ERROR_INVALID_FUNCTION,
        ERROR_INVALID_LEVEL,
        ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
    ]
    .iter()
    .any(|code| error.raw_os_error() == i32::try_from(*code).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> RootIdentity {
        RootIdentity {
            path: "/work/a".into(),
            volume: 1,
            file: 2,
            created: CreationTime::Known { unix_ns: 3 },
        }
    }

    #[test]
    fn only_the_same_object_at_the_same_path_compares_equal() {
        assert!(identity().same(&identity()));
        let changed: [fn(&mut RootIdentity); 5] = [
            |root| root.path = "/work/A".into(),
            |root| root.volume = 9,
            |root| root.file = 9,
            |root| root.created = CreationTime::Known { unix_ns: 9 },
            |root| root.created = CreationTime::Unsupported,
        ];
        for change in changed {
            let mut other = identity();
            change(&mut other);
            assert!(!identity().same(&other), "{other:?}");
            assert_ne!(identity().canonical_bytes(), other.canonical_bytes());
        }
    }

    #[test]
    fn canonical_bytes_are_fixed() {
        let mut expected = vec![0, 0, 0, 0, 0, 0, 0, 7];
        expected.extend(b"/work/a");
        expected.extend([0, 0, 0, 0, 0, 0, 0, 1]);
        expected.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
        expected.extend([1, 0, 0, 0, 0, 0, 0, 0, 3]);
        assert_eq!(identity().canonical_bytes(), expected);
    }

    /// Access denied, a lost network path and a busy device are failures. They
    /// do not select the weaker identity.
    #[cfg(windows)]
    #[test]
    fn only_an_unsupported_query_selects_the_older_identity() {
        for (code, unsupported) in [
            (1, true),
            (50, true),
            (87, true),
            (124, true),
            (5, false),
            (21, false),
            (59, false),
            (170, false),
        ] {
            let error = std::io::Error::from_raw_os_error(code);
            assert_eq!(unsupported_query(&error), unsupported, "{error}");
        }
    }

    #[test]
    fn a_directory_recreated_at_the_same_path_is_another_root() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let (root, kept) = (owner.path().join("root"), owner.path().join("kept"));
        fs::create_dir(&root)?;
        let first = RootIdentity::of(&root)?;
        fs::write(root.join("a.txt"), b"content")?;
        assert!(
            first.same(&RootIdentity::of(&root)?),
            "content is no identity"
        );
        // The first directory still exists, so its file ID cannot be reused.
        fs::rename(&root, &kept)?;
        assert!(
            RootIdentity::of(&root).is_err(),
            "a missing root is unknown"
        );
        fs::create_dir(&root)?;
        let second = RootIdentity::of(&root)?;
        assert_eq!(first.path, second.path);
        assert!(!first.same(&second));
        fs::write(owner.path().join("file"), b"x")?;
        assert!(RootIdentity::of(&owner.path().join("file")).is_err());
        Ok(())
    }

    /// Rename and move keep the folder. One that is made anew at the path is
    /// another folder, and a file is none.
    #[test]
    fn a_folder_is_known_under_every_name() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let (one, two) = (owner.path().join("one"), owner.path().join("two"));
        fs::create_dir(&one)?;
        let first = FolderIdentity::of(&one)?.context("a folder")?;
        fs::rename(&one, &two)?;
        fs::create_dir(&one)?;
        let moved = FolderIdentity::of(&two)?.context("a folder")?;
        assert_eq!(moved, first);
        assert!(first.is_still(&moved)?);
        assert!(!first.is_still(&FolderIdentity::of(&one)?.context("a folder")?)?);
        let file = owner.path().join("file");
        fs::write(&file, b"x")?;
        assert_eq!(FolderIdentity::of(&file)?, None);
        assert!(FolderIdentity::of(&owner.path().join("missing")).is_err());
        assert!(FolderIdentity::of_opened(&fs::File::open(&file)?).is_err());
        Ok(())
    }

    /// Linux gives the number of a deleted folder to a new one, so the creation
    /// time decides there. Without it nothing is said. Elsewhere the number
    /// decides, also if a program changed the creation time.
    #[test]
    fn a_reused_number_is_another_folder_only_where_numbers_are_reused() -> Result<()> {
        let folder = |file, created: Option<i64>| FolderIdentity {
            volume: 1,
            file,
            created: created.into(),
        };
        let first = folder(2, Some(3));
        assert!(!first.is_still(&folder(4, Some(3)))?);
        assert!(!first.is_still(&FolderIdentity { volume: 9, ..first })?);
        assert!(first.is_still(&first)?);
        if cfg!(target_os = "linux") {
            assert!(!first.is_still(&folder(2, Some(9)))?);
            assert!(first.is_still(&folder(2, None)).is_err());
            assert!(!folder(2, None).lasts());
        } else {
            assert!(first.is_still(&folder(2, Some(9)))?);
            assert!(first.is_still(&folder(2, None))?);
            assert!(folder(2, None).lasts());
        }
        Ok(())
    }
}

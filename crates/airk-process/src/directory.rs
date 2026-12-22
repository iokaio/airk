// SPDX-License-Identifier: Apache-2.0
//! Opened directory objects and raw native identities. No ownership policy,
//! record serialization or path-derived authority lives here. Explicit raw
//! directory flush/disposition operations retain their own narrow guarantees.
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

mod entries;
#[cfg(target_os = "linux")]
mod host_link;
mod mutation;
mod pending;
pub use entries::EntryKind;
pub use pending::PendingFileProof;
pub mod publication;
#[cfg(windows)]
mod streams;
#[cfg(windows)]
pub use streams::{directory_has_streams, require_default_stream};

/// Native identity facts from an open handle, without a persisted encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectIdentity {
    Windows {
        volume_serial: u64,
        file_id: [u8; 16],
    },
    Unix {
        device: u64,
        inode: u64,
    },
}

/// Observe an already-open object. This does not assert how its caller opened
/// it, whether a path still names it, or whether the user owns it.
pub fn identity(file: &File) -> io::Result<ObjectIdentity> {
    platform::identity(file)
}

/// Mark an exclusively created file for deletion using the creation handle.
/// The handle must still be held by its creator and grant DELETE access.
#[cfg(windows)]
pub fn discard_created_file(file: &File) -> io::Result<()> {
    platform::dispose(file)
}

#[derive(Debug)]
struct Node {
    file: File,
    // Windows must retain every ancestor's no-delete-share handle. Unix also
    // keeps this chain, but directory renames remain possible there.
    parent: Option<Arc<Node>>,
}

/// A directory opened without following any path component's redirection,
/// except that `open` on Linux follows a host link above it (`host_link`).
/// Children open relative to its pinned object on Unix. Windows retains
/// no-delete-share handles for every component to pin their names as well.
#[derive(Clone, Debug)]
pub struct OpenedDirectory {
    node: Arc<Node>,
    path: PathBuf,
}

/// Shares equivalent open objects within one directory observation on Unix.
/// Each name still opens relative to its freshly checked parent. Weak cache
/// entries never extend custody.
#[derive(Default)]
pub struct DirectoryHandles {
    #[cfg(unix)]
    live: std::collections::BTreeMap<PathBuf, std::sync::Weak<Node>>,
}

impl DirectoryHandles {
    pub fn open(&mut self, path: &Path) -> io::Result<OpenedDirectory> {
        #[cfg(unix)]
        {
            OpenedDirectory::open_with(path, |directory| self.retain(directory))
        }
        #[cfg(windows)]
        OpenedDirectory::open(path)
    }

    pub fn open_child(
        &mut self,
        parent: &OpenedDirectory,
        name: &OsStr,
    ) -> io::Result<OpenedDirectory> {
        let directory = parent.open_child(name)?;
        #[cfg(unix)]
        {
            self.retain(directory)
        }
        #[cfg(windows)]
        Ok(directory)
    }

    #[cfg(unix)]
    fn retain(&mut self, mut directory: OpenedDirectory) -> io::Result<OpenedDirectory> {
        if let Some(previous) = self
            .live
            .get(&directory.path)
            .and_then(std::sync::Weak::upgrade)
        {
            let same_parent = match (&previous.parent, &directory.node.parent) {
                (Some(old), Some(now)) => Arc::ptr_eq(old, now),
                (None, None) => true,
                _ => false,
            };
            if same_parent && identity(&previous.file)? == directory.identity()? {
                directory.node = previous;
                return Ok(directory);
            }
        }
        self.live
            .insert(directory.path.clone(), Arc::downgrade(&directory.node));
        Ok(directory)
    }
}

#[cfg(windows)]
struct PendingRemoval {
    file: File,
    restore: bool,
}
#[cfg(windows)]
impl Drop for PendingRemoval {
    fn drop(&mut self) {
        if self.restore {
            // Restore on unwind, and retry if an explicit cancellation failed.
            // A hard OS failure remains an unknown outcome, never proof that
            // foreign bytes were preserved.
            let _ = platform::set_disposition(&self.file, false);
        }
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn split_absolute(path: &Path) -> io::Result<(PathBuf, Vec<OsString>)> {
    if !path.is_absolute() {
        return Err(invalid("directory path must be absolute"));
    }
    let mut root = PathBuf::new();
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            #[cfg(windows)]
            Component::Prefix(prefix) => {
                if !matches!(
                    prefix.kind(),
                    std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
                ) {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "directory pinning requires a local drive path",
                    ));
                }
                root.push(prefix.as_os_str());
            }
            Component::RootDir => root.push(component.as_os_str()),
            Component::Normal(name) => names.push(name.to_owned()),
            _ => return Err(invalid("directory path contains a non-normal component")),
        }
    }
    if !root.is_absolute() {
        return Err(invalid("directory path has no supported root"));
    }
    Ok((root, names))
}

pub fn validate_child_name(name: &OsStr) -> io::Result<()> {
    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(Component::Normal(_))) || parts.next().is_some() {
        return Err(invalid("directory child must be one normal component"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        if name.encode_wide().any(|character| {
            [0, u16::from(b':'), u16::from(b'/'), u16::from(b'\\')].contains(&character)
        }) {
            return Err(invalid(
                "directory child contains NUL or an alternate stream",
            ));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        if name
            .as_bytes()
            .iter()
            .any(|byte| *byte == 0 || *byte == b'/')
        {
            return Err(invalid("directory child contains NUL or a separator"));
        }
    }
    Ok(())
}

fn require_directory(file: &File) -> io::Result<()> {
    let metadata = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(invalid("redirected directory refused"));
        }
    }
    if !metadata.is_dir() {
        return Err(invalid("object is not a directory"));
    }
    Ok(())
}

/// The directory `name` below `parent`, opened without following a link.
fn open_node(parent: &Arc<Node>, name: &OsStr, path: &Path) -> io::Result<Arc<Node>> {
    let file = platform::open_child(&parent.file, name, path)?;
    require_directory(&file)?;
    Ok(Arc::new(Node {
        file,
        parent: Some(Arc::clone(parent)),
    }))
}

impl OpenedDirectory {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_with(path, Ok)
    }

    fn open_with(path: &Path, retain: impl FnMut(Self) -> io::Result<Self>) -> io::Result<Self> {
        Self::walk(
            path,
            retain,
            #[cfg(target_os = "linux")]
            host_link::administrators,
        )
    }

    fn walk(
        path: &Path,
        mut retain: impl FnMut(Self) -> io::Result<Self>,
        #[cfg(target_os = "linux")] trust: host_link::Trust,
    ) -> io::Result<Self> {
        let (root, names) = split_absolute(path)?;
        let file = platform::open_root(&root)?;
        require_directory(&file)?;
        let mut directory = retain(Self {
            node: Arc::new(Node { file, parent: None }),
            path: root,
        })?;
        let Some((last, above)) = names.split_last() else {
            return Ok(directory);
        };
        #[cfg(target_os = "linux")]
        let mut links = host_link::LINKS;
        for name in above {
            let child = directory.open_child(name);
            #[cfg(target_os = "linux")]
            let child = child
                .or_else(|refused| host_link::follow(&directory, name, refused, &mut links, trust));
            directory = retain(child?)?;
        }
        // The opened folder itself is never reached through a link.
        retain(directory.open_child(last)?)
    }

    pub fn open_child(&self, name: &OsStr) -> io::Result<Self> {
        validate_child_name(name)?;
        let path = self.path.join(name);
        Ok(Self {
            node: open_node(&self.node, name, &path)?,
            path,
        })
    }

    pub fn identity(&self) -> io::Result<ObjectIdentity> {
        identity(&self.node.file)
    }

    /// Pinned ancestors, starting with the immediate parent. These are the
    /// folders that the walk opened: behind a host link they are those of the
    /// link's target, not the components of the requested path.
    pub fn ancestor_files(&self) -> impl Iterator<Item = &File> {
        std::iter::successors(self.node.parent.as_deref(), |node| node.parent.as_deref())
            .map(|node| &node.file)
    }

    /// The pinned object for handle-based native policy checks. No named path
    /// returned here can be mistaken for a continuing authority guarantee.
    pub fn as_file(&self) -> &File {
        &self.node.file
    }

    /// Flush changes to this exact directory object. Windows acquires a
    /// separate write-capable handle while the original ancestor pins remain
    /// live. Permission and unsupported-filesystem errors are returned.
    pub fn sync_all(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            self.node.file.sync_all()
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::{
                Foundation::GENERIC_WRITE,
                Storage::FileSystem::{
                    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
                    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
                },
            };
            let writable = std::fs::OpenOptions::new()
                .write(true)
                .access_mode(
                    GENERIC_WRITE | FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL,
                )
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&self.path)?;
            require_directory(&writable)?;
            if identity(&writable)? != self.identity()? {
                return Err(invalid("directory changed before flush"));
            }
            writable.sync_all()
        }
    }

    /// Remove one empty directory only if the opened object has the exact
    /// expected native identity. Unix has no qualified atomic identity-bound
    /// primitive here and returns Unsupported without attempting unlinkat.
    pub fn remove_child_if_matches(
        &self,
        name: &OsStr,
        expected: ObjectIdentity,
    ) -> io::Result<()> {
        validate_child_name(name)?;
        #[cfg(windows)]
        {
            let is_expected = |child: &File| Ok(identity(child)? == expected);
            if self.remove_verified_directory(name, is_expected)? {
                Ok(())
            } else {
                Err(invalid("directory removal identity mismatch"))
            }
        }
        #[cfg(unix)]
        {
            let _ = expected;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "atomic identity-bound directory removal is unqualified on Unix",
            ))
        }
    }

    /// Windows-only exact opened-file removal. The caller checks ownership,
    /// aliases and content using the stable open object; false preserves it.
    pub fn remove_file_if(
        &self,
        name: &OsStr,
        predicate: impl FnOnce(&mut File, &PendingFileProof) -> io::Result<bool>,
    ) -> io::Result<bool> {
        validate_child_name(name)?;
        #[cfg(windows)]
        {
            let file = self.open_for_removal(name)?;
            self.dispose_if(name, file, predicate)
        }
        #[cfg(unix)]
        {
            let _ = predicate;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "exact opened-file disposition is unqualified on Unix",
            ))
        }
    }

    #[cfg(windows)]
    fn open_for_removal(&self, name: &OsStr) -> io::Result<File> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_READ,
        };
        validate_child_name(name)?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .access_mode(DELETE | FILE_GENERIC_READ)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.path.join(name))?;
        mutation::require_file(&file)?;
        Ok(file)
    }

    #[cfg(windows)]
    fn dispose_if(
        &self,
        name: &OsStr,
        file: File,
        predicate: impl FnOnce(&mut File, &PendingFileProof) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let original_identity = identity(&file)?;
        // Pending deletion freezes every stream name; default-stream share
        // exclusion alone does not prevent a concurrent new ADS.
        platform::set_disposition(&file, true)?;
        let mut pending = PendingRemoval {
            file,
            restore: true,
        };
        let checked = (|| {
            let proof = PendingFileProof::new(&pending.file, original_identity)?;
            self.require_default_stream(name, &pending.file)?;
            predicate(&mut pending.file, &proof)
        })();
        match checked {
            Ok(true) => {}
            other => {
                platform::set_disposition(&pending.file,false).map_err(|restore|io::Error::new(restore.kind(),format!("file deletion refusal could not restore pending state: {restore}; original result: {other:?}")))?;
                pending.restore = false;
                return other;
            }
        }
        pending.restore = false;
        drop(pending);
        self.sync_all()?;
        Ok(true)
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::{
        ffi::CString,
        fs::OpenOptions,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{
                ffi::OsStrExt,
                fs::{MetadataExt, OpenOptionsExt},
            },
        },
    };

    pub(super) fn open_root(path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
    }

    pub(super) fn open_child(parent: &File, name: &OsStr, _path: &Path) -> io::Result<File> {
        let name =
            CString::new(name.as_bytes()).map_err(|_| invalid("directory child contains NUL"))?;
        // SAFETY: parent is an owned open directory; name is one NUL-terminated
        // component, flags do not create anything, and a fresh fd is returned.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful openat returned an unowned fresh descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub(super) fn identity(file: &File) -> io::Result<ObjectIdentity> {
        let metadata = file.metadata()?;
        Ok(ObjectIdentity::Unix {
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        fs::OpenOptions,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
        FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo,
        GetFileInformationByHandleEx, READ_CONTROL,
    };

    pub(super) fn open_root(path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            // Metadata-only opens do not participate in Windows sharing
            // checks. Directory read access is required for the omitted
            // FILE_SHARE_DELETE to prevent a rename, including empty roots.
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }

    pub(super) fn open_child(_parent: &File, _name: &OsStr, path: &Path) -> io::Result<File> {
        // Every ancestor remains open without FILE_SHARE_DELETE, so this path
        // cannot be redirected through an ancestor rename or replacement.
        open_root(path)
    }

    pub(super) fn identity(file: &File) -> io::Result<ObjectIdentity> {
        let mut information = FILE_ID_INFO::default();
        // SAFETY: file is a live owned handle and information is initialized
        // output storage with the exact FILE_ID_INFO size supplied to Windows.
        let observed = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut information as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if observed == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ObjectIdentity::Windows {
            volume_serial: information.VolumeSerialNumber,
            file_id: information.FileId.Identifier,
        })
    }
    pub(super) fn dispose(file: &File) -> io::Result<()> {
        set_disposition(file, true)
    }
    pub(super) fn set_disposition(file: &File, delete: bool) -> io::Result<()> {
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
        };
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: delete };
        // SAFETY: caller owns a DELETE-capable exact object handle; initialized
        // disposition structure with its documented size. No pathname removal.
        let result = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&disposition as *const FILE_DISPOSITION_INFO).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if result == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;

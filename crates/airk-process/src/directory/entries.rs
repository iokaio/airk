// SPDX-License-Identifier: Apache-2.0
//! Looking at the entries of a pinned directory, and removing one of them,
//! without resolving the directory's path again.
use super::*;

/// What stands under one name. A link is reported and never followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Directory,
    File,
    /// A symbolic link, a junction, a mounted folder or another reparse point.
    Redirected,
    Other,
}

impl OpenedDirectory {
    /// Observe one name. Unix asks the held descriptor. Windows asks by path
    /// while the ancestor handles pin every name in it.
    pub fn entry_kind(&self, name: &OsStr) -> io::Result<EntryKind> {
        validate_child_name(name)?;
        #[cfg(unix)]
        {
            use std::{ffi::CString, mem::MaybeUninit, os::fd::AsRawFd, os::unix::ffi::OsStrExt};
            let name = CString::new(name.as_bytes()).map_err(|_| invalid("NUL in entry name"))?;
            let mut stat = MaybeUninit::<libc::stat>::uninit();
            // SAFETY: the pinned fd and C string are live; stat is writable native storage.
            if unsafe {
                libc::fstatat(
                    self.as_file().as_raw_fd(),
                    name.as_ptr(),
                    stat.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            } != 0
            {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: a successful fstatat initialized the output.
            let mode = unsafe { stat.assume_init() }.st_mode;
            Ok(match mode & libc::S_IFMT {
                libc::S_IFDIR => EntryKind::Directory,
                libc::S_IFREG => EntryKind::File,
                libc::S_IFLNK => EntryKind::Redirected,
                _ => EntryKind::Other,
            })
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            let metadata = std::fs::symlink_metadata(self.path.join(name))?;
            Ok(
                if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    EntryKind::Redirected
                } else if metadata.is_dir() {
                    EntryKind::Directory
                } else if metadata.is_file() {
                    EntryKind::File
                } else {
                    EntryKind::Other
                },
            )
        }
    }

    /// The names in this directory, in no order. More than `limit` refuses.
    pub fn entry_names(&self, limit: usize) -> io::Result<Vec<OsString>> {
        let (names, truncated) = self.entry_names_prefix(limit)?;
        if truncated {
            return Err(io::Error::other("the directory has too many entries"));
        }
        Ok(names)
    }

    /// A bounded prefix of the held directory's names and whether more exist.
    pub fn entry_names_prefix(&self, limit: usize) -> io::Result<(Vec<OsString>, bool)> {
        #[cfg(windows)]
        {
            let mut names = Vec::new();
            for entry in std::fs::read_dir(&self.path)? {
                if names.len() == limit {
                    return Ok((names, true));
                }
                names.push(entry?.file_name());
            }
            Ok((names, false))
        }
        #[cfg(unix)]
        {
            use std::{
                ffi::CStr,
                os::{fd::AsRawFd, unix::ffi::OsStringExt},
            };
            struct Stream(*mut libc::DIR);
            impl Drop for Stream {
                fn drop(&mut self) {
                    // SAFETY: this owner closes its live stream exactly once.
                    unsafe { libc::closedir(self.0) };
                }
            }
            // A second description of the same object, so that reading does
            // not move the held descriptor's position.
            // SAFETY: held directory fd and a terminated constant name.
            let fd = unsafe {
                libc::openat(
                    self.as_file().as_raw_fd(),
                    c".".as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
                )
            };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: fd is fresh and owned; on success the stream owns it.
            let stream = unsafe { libc::fdopendir(fd) };
            if stream.is_null() {
                let error = io::Error::last_os_error();
                // SAFETY: a failed fdopendir left the fd with this function.
                unsafe { libc::close(fd) };
                return Err(error);
            }
            let stream = Stream(stream);
            let mut names = Vec::new();
            loop {
                // SAFETY: errno is this thread's slot. Clearing it separates
                // the end of the stream from an error.
                unsafe { *errno() = 0 };
                // SAFETY: the stream is live and used by this thread only.
                let entry = unsafe { libc::readdir(stream.0) };
                if entry.is_null() {
                    let error = io::Error::last_os_error();
                    return if error.raw_os_error() == Some(0) {
                        Ok((names, false))
                    } else {
                        Err(error)
                    };
                }
                // SAFETY: a returned entry has a terminated name that is valid
                // until the next readdir.
                let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
                if name == b"." || name == b".." {
                    continue;
                }
                if names.len() == limit {
                    return Ok((names, true));
                }
                names.push(OsString::from_vec(name.to_vec()));
            }
        }
    }

    /// Remove one empty directory below the held descriptor. This does not
    /// compare its identity; the caller does so directly before.
    #[cfg(unix)]
    pub fn unlink_empty_directory(&self, name: &OsStr) -> io::Result<()> {
        use std::{ffi::CString, os::fd::AsRawFd, os::unix::ffi::OsStrExt};
        validate_child_name(name)?;
        let name = CString::new(name.as_bytes()).map_err(|_| invalid("NUL in entry name"))?;
        // SAFETY: held parent fd and one terminated component. The kernel
        // refuses a directory that has entries, and anything else.
        if unsafe {
            libc::unlinkat(
                self.as_file().as_raw_fd(),
                name.as_ptr(),
                libc::AT_REMOVEDIR,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        self.sync_all()
    }

    /// Remove one file after `verify` accepted it. The check runs on the same
    /// handle that deletes, with other writers excluded, before any deletion
    /// is pending. A process that ends during the check leaves the file.
    #[cfg(windows)]
    pub fn remove_verified_file(
        &self,
        name: &OsStr,
        verify: impl FnOnce(&mut File) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let mut file = self.open_for_removal(name)?;
        self.require_default_stream(name, &file)?;
        if !verify(&mut file)? {
            return Ok(false);
        }
        self.dispose_if(name, file, |_, _| Ok(true))
    }

    /// Remove one empty directory after `verify` accepted it, on the handle
    /// that deletes. Windows refuses a directory that has entries.
    #[cfg(windows)]
    pub fn remove_verified_directory(
        &self,
        name: &OsStr,
        verify: impl FnOnce(&File) -> io::Result<bool>,
    ) -> io::Result<bool> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
        };
        validate_child_name(name)?;
        let child = std::fs::OpenOptions::new()
            .read(true)
            .access_mode(DELETE | FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.path.join(name))?;
        require_directory(&child)?;
        if !verify(&child)? {
            return Ok(false);
        }
        platform::dispose(&child)?;
        drop(child);
        self.sync_all()?;
        Ok(true)
    }
}

#[cfg(target_os = "macos")]
unsafe fn errno() -> *mut libc::c_int {
    // SAFETY: returns the calling thread's slot.
    unsafe { libc::__error() }
}

#[cfg(all(unix, not(target_os = "macos")))]
unsafe fn errno() -> *mut libc::c_int {
    // SAFETY: returns the calling thread's slot.
    unsafe { libc::__errno_location() }
}

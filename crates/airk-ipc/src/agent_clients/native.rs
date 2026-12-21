// SPDX-License-Identifier: Apache-2.0
//! What the settings writer needs from the system: the access of a file, and
//! one exchange of two names. No decision is made here.
use airk_process::directory::OpenedDirectory;
use std::{ffi::OsStr, fs::File, io, path::Path};

/// Another program holds the file for the moment.
pub(super) fn busy(error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{
            ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, ERROR_UNABLE_TO_REMOVE_REPLACED,
        };
        // The last one leaves both files under their names.
        error.raw_os_error().is_some_and(|code| {
            [
                ERROR_SHARING_VIOLATION,
                ERROR_LOCK_VIOLATION,
                ERROR_UNABLE_TO_REMOVE_REPLACED,
            ]
            .contains(&code.cast_unsigned())
        })
    }
    #[cfg(unix)]
    {
        error.raw_os_error() == Some(libc::EBUSY)
    }
}

/// Flush the names in a folder. A file system that has no such flush is no
/// failure.
pub(super) fn flush(folder: &OpenedDirectory) -> io::Result<()> {
    folder.sync_all().or_else(|error| {
        #[cfg(windows)]
        let unsupported = {
            use windows_sys::Win32::Foundation::{ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED};
            [ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED]
        }
        .map(u32::cast_signed);
        #[cfg(unix)]
        let unsupported = [libc::EINVAL, libc::ENOTSUP, libc::EOPNOTSUPP, libc::ENOSYS];
        if error
            .raw_os_error()
            .is_some_and(|code| unsupported.contains(&code))
        {
            Ok(())
        } else {
            Err(error)
        }
    })
}

/// Who may do what with a file, as far as an exchange must keep it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Access {
    own: bool,
    read_only: bool,
    #[cfg(windows)]
    grants: Grants,
    #[cfg(windows)]
    streams: bool,
    #[cfg(unix)]
    mode: u32,
    #[cfg(unix)]
    group: u32,
    #[cfg(unix)]
    extended: bool,
}

impl Access {
    #[cfg(windows)]
    pub fn of(file: &File) -> io::Result<Self> {
        Ok(Self {
            own: airk_process::windows_owner::file_owned_by_current_token(file)
                .map_err(io::Error::other)?,
            read_only: file.metadata()?.permissions().readonly(),
            grants: grants(file)?,
            streams: airk_process::directory::require_default_stream(Path::new(""), file).is_err(),
        })
    }

    #[cfg(unix)]
    pub fn of(file: &File) -> io::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata()?;
        Ok(Self {
            // SAFETY: geteuid takes no pointers and has no failure mode.
            own: metadata.uid() == unsafe { libc::geteuid() },
            read_only: metadata.mode() & 0o200 == 0,
            mode: metadata.mode() & 0o7777,
            group: metadata.gid(),
            extended: crate::endpoint::has_extended_access(file).map_err(io::Error::other)?,
        })
    }

    /// Asked before the first byte is read.
    pub fn require_own(&self) -> io::Result<()> {
        if self.own {
            Ok(())
        } else {
            Err(io::Error::other("it belongs to another account"))
        }
    }

    /// Whether an exchange can keep everything about this file.
    pub fn require_replaceable(&self) -> io::Result<()> {
        self.require_own()?;
        if self.read_only {
            return Err(io::Error::other("it is read-only"));
        }
        #[cfg(windows)]
        if self.grants.entries.is_none() {
            return Err(io::Error::other(
                "it has no Windows access control list to preserve",
            ));
        }
        #[cfg(windows)]
        if self.streams {
            return Err(io::Error::other("it has named data streams"));
        }
        #[cfg(unix)]
        if self.extended {
            return Err(io::Error::other("it has an access control list"));
        }
        Ok(())
    }

    /// Prepare the new file while it is empty. On Windows the exchange itself
    /// moves the access of the old file to the new one, which stays private
    /// until then. On Unix the new file must have exactly this access now. An
    /// access list that the folder adds would let in someone else.
    pub fn give(&self, file: &File) -> io::Result<()> {
        #[cfg(windows)]
        let _ = file;
        #[cfg(unix)]
        {
            use std::os::{
                fd::AsRawFd,
                unix::fs::{MetadataExt, PermissionsExt},
            };
            if file.metadata()?.gid() != self.group {
                // SAFETY: live descriptor; -1 leaves the owner as it is.
                let done = unsafe { libc::fchown(file.as_raw_fd(), libc::uid_t::MAX, self.group) };
                if done != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            file.set_permissions(std::fs::Permissions::from_mode(self.mode))?;
            if Self::of(file)? != *self {
                return Err(io::Error::other("its permissions cannot be kept"));
            }
        }
        Ok(())
    }
}

/// The access list, for a comparison only: its entries in their native form
/// (`None` lets everyone in) and whether the folder's entries are kept out.
/// Marks that only say how Windows computed inherited entries are not part of
/// it, because an exchange sets them.
#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Grants {
    protected: bool,
    entries: Option<Vec<u8>>,
}

#[cfg(windows)]
fn grants(file: &File) -> io::Result<Grants> {
    use std::{os::windows::io::AsRawHandle, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, GetAclInformation, GetSecurityDescriptorControl,
            SE_DACL_PROTECTED,
        },
    };
    let (mut descriptor, mut list) = (null_mut(), null_mut::<ACL>());
    // SAFETY: live handle with read access and writable outputs.
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut list,
            null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status.cast_signed()));
    }
    let (mut control, mut revision) = (0, 0);
    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: Windows returned one valid descriptor and a list inside it, or a
    // null list. The bytes in use are copied before the one free.
    unsafe {
        let mut read = GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) != 0;
        let mut entries = None;
        if read && !list.is_null() {
            read = GetAclInformation(
                list,
                (&raw mut size).cast(),
                size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            ) != 0;
            let header = size_of::<ACL>();
            if read {
                entries = Some(
                    std::slice::from_raw_parts(
                        list.cast::<u8>().add(header),
                        (size.AclBytesInUse as usize).saturating_sub(header),
                    )
                    .to_vec(),
                );
            }
        }
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if !read {
            return Err(error);
        }
        Ok(Grants {
            protected: control & SE_DACL_PROTECTED != 0,
            entries,
        })
    }
}

/// Exchange `target` for the file `from` in one held folder.
pub(super) fn swap(
    folder: &OpenedDirectory,
    folder_path: &Path,
    target: &OsStr,
    from: &OsStr,
    out: &OsStr,
) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
        let wide = |name: &OsStr| -> Vec<u16> {
            folder_path
                .join(name)
                .as_os_str()
                .encode_wide()
                .chain([0])
                .collect()
        };
        let (target, from, out) = (wide(target), wide(from), wide(out));
        // SAFETY: three terminated paths. The caller holds the folder and all
        // above it. No flag is set, so an error in the access list is reported.
        let done = unsafe {
            ReplaceFileW(
                target.as_ptr(),
                from.as_ptr(),
                out.as_ptr(),
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        let _ = folder;
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::{ffi::CString, os::fd::AsRawFd, os::unix::ffi::OsStrExt};
        let name = |name: &OsStr| CString::new(name.as_bytes()).map_err(io::Error::other);
        let (target, from) = (name(target)?, name(from)?);
        let held = folder.as_file().as_raw_fd();
        // SAFETY: a held folder and two terminated names. Both must exist, so
        // this cannot bring back a file that the user deleted.
        #[cfg(target_os = "linux")]
        let done = unsafe {
            // Static musl exports no wrapper.
            libc::syscall(
                libc::SYS_renameat2,
                held,
                from.as_ptr(),
                held,
                target.as_ptr(),
                libc::RENAME_EXCHANGE,
            )
        };
        // SAFETY: as above, with the flag of macOS.
        #[cfg(target_os = "macos")]
        let done = unsafe {
            libc::renameatx_np(
                held,
                from.as_ptr(),
                held,
                target.as_ptr(),
                libc::RENAME_SWAP,
            )
        };
        let _ = (folder_path, out);
        if done != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (folder, folder_path, target, from, out);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

#[cfg(all(test, windows))]
#[test]
fn windows_exchange_refuses_a_missing_access_list() {
    let access = Access {
        own: true,
        read_only: false,
        grants: Grants {
            protected: false,
            entries: None,
        },
        streams: false,
    };
    assert!(
        access
            .require_replaceable()
            .unwrap_err()
            .to_string()
            .contains("no Windows access control list")
    );
}

// SPDX-License-Identifier: Apache-2.0
//! Privacy policy on an already-open object. Callers own no-follow traversal,
//! native identity, continued ancestor pins and publication/durability proof.
use anyhow::{Result, ensure};
use std::fs::File;

#[derive(Clone, Copy)]
enum Policy {
    PrivateDirectory,
    PrivateMetadata,
    SecretFile,
    #[cfg(windows)]
    PrivatePendingMetadata,
    ProtectedParent,
    #[cfg(windows)]
    TrustedLibrary,
    #[cfg(any(test, feature = "test-support"))]
    FixtureParent,
    #[cfg(any(test, feature = "test-support"))]
    FixtureAncestor,
}

pub fn require_private_directory_handle(file: &File) -> Result<()> {
    require(file, Policy::PrivateDirectory)
}
pub fn require_private_metadata_handle(file: &File) -> Result<()> {
    require(file, Policy::PrivateMetadata)
}
#[cfg(windows)]
pub fn require_private_pending_metadata_handle(
    file: &File,
    proof: &airk_process::directory::PendingFileProof,
) -> Result<()> {
    proof.validate(file)?;
    require(file, Policy::PrivatePendingMetadata)
}

pub(crate) fn require_secret_file_handle(file: &File) -> Result<()> {
    require(file, Policy::SecretFile)
}

pub fn require_protected_parent_handle(file: &File) -> Result<()> {
    require(file, Policy::ProtectedParent)
}

/// Protect an optional native library or search directory pinned by the caller.
/// Windows servicing can own or update Program Files entries.
#[cfg(windows)]
pub fn require_trusted_library_handle(file: &File) -> Result<()> {
    require(file, Policy::TrustedLibrary)
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn require_fixture_parent(
    directory: &airk_process::directory::OpenedDirectory,
) -> Result<()> {
    require(directory.as_file(), Policy::FixtureParent)?;
    for ancestor in directory.ancestor_files() {
        require(ancestor, Policy::FixtureAncestor)?;
    }
    Ok(())
}

fn require(file: &File, policy: Policy) -> Result<()> {
    let metadata = file.metadata()?;
    ensure!(
        match policy {
            Policy::PrivateMetadata | Policy::SecretFile => metadata.is_file(),
            #[cfg(windows)]
            Policy::PrivatePendingMetadata => metadata.is_file(),
            #[cfg(windows)]
            Policy::TrustedLibrary => metadata.is_dir() || metadata.is_file(),
            _ => metadata.is_dir(),
        },
        "private policy object has wrong type"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: scalar effective-UID observation has no pointers/failure mode.
        let user = unsafe { libc::geteuid() };
        let mode = metadata.mode();
        match policy {
            Policy::PrivateDirectory => ensure!(
                metadata.uid() == user && mode & 0o7777 == 0o700,
                "directory is not owner-private"
            ),
            Policy::PrivateMetadata | Policy::SecretFile => ensure!(
                metadata.uid() == user && metadata.nlink() == 1 && mode & 0o7777 == 0o600,
                "metadata file is not owner-private"
            ),
            Policy::ProtectedParent => ensure!(
                (metadata.uid() == user || metadata.uid() == 0)
                    && (mode & 0o022 == 0 || metadata.uid() == 0 && mode & 0o1000 != 0),
                "parent permits foreign mutation"
            ),
            #[cfg(any(test, feature = "test-support"))]
            Policy::FixtureParent | Policy::FixtureAncestor => {
                let ancestor = matches!(policy, Policy::FixtureAncestor);
                ensure!(
                    (metadata.uid() == user && user != 0 || ancestor && metadata.uid() == 0)
                        && mode & 0o1022 == 0,
                    "fixture ancestry has a foreign owner or permits foreign mutation"
                );
                #[cfg(target_os = "macos")]
                require_no_extended_acl(file)?;
            }
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
        };
        ensure!(
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "redirected private policy object"
        );
        if matches!(policy, Policy::PrivateMetadata | Policy::SecretFile) {
            let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: the live owned file and initialized fixed output are valid.
            ensure!(
                unsafe {
                    GetFileInformationByHandle(file.as_raw_handle().cast(), &mut information)
                } != 0,
                "cannot inspect private metadata aliases"
            );
            ensure!(information.nNumberOfLinks == 1, "aliased private metadata");
        }
        windows::require(file, policy)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{ffi::c_void, io, mem, os::windows::io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            ACCESS_ALLOWED_ACE,
            Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorControl,
            OWNER_SECURITY_INFORMATION, SE_DACL_PRESENT, SE_DACL_PROTECTED,
        },
        System::SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE},
    };

    struct Allocation(*mut c_void);
    impl Drop for Allocation {
        fn drop(&mut self) {
            unsafe {
                LocalFree(self.0);
            }
        }
    }

    fn sid_string(sid: *mut c_void) -> Result<String> {
        let mut text = std::ptr::null_mut();
        // SAFETY: SID belongs to a successful live OS security descriptor;
        // writable output receives an OS allocation, freed after conversion.
        ensure!(
            unsafe { ConvertSidToStringSidW(sid, &mut text) } != 0,
            "cannot inspect private owner SID"
        );
        let _allocation = Allocation(text.cast());
        let mut length = 0;
        // SAFETY: the successful conversion returns a terminated UTF-16 string.
        unsafe {
            while *text.add(length) != 0 {
                length += 1;
            }
        }
        Ok(String::from_utf16(unsafe {
            std::slice::from_raw_parts(text, length)
        })?)
    }

    pub(super) fn require(file: &File, policy: Policy) -> Result<()> {
        let user = crate::endpoint::current_user()?;
        let (mut descriptor, mut owner, mut dacl) = (
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        // SAFETY: live READ_CONTROL handle and writable output pointers. All
        // returned pointers remain inside the OS allocation until it is freed.
        let status = unsafe {
            GetSecurityInfo(
                file.as_raw_handle().cast(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32).into());
        }
        let _descriptor = Allocation(descriptor);
        ensure!(
            !owner.is_null() && !dacl.is_null(),
            "private object has unrestricted security"
        );
        let owner = sid_string(owner)?;
        #[cfg(any(test, feature = "test-support"))]
        let fixture_ancestor = matches!(policy, Policy::FixtureAncestor);
        #[cfg(not(any(test, feature = "test-support")))]
        let fixture_ancestor = false;
        #[cfg(any(test, feature = "test-support"))]
        let fixture_parent = matches!(policy, Policy::FixtureParent);
        #[cfg(not(any(test, feature = "test-support")))]
        let fixture_parent = false;
        const TRUSTED_INSTALLER: &str =
            "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
        let library = matches!(policy, Policy::TrustedLibrary);
        let parent =
            matches!(policy, Policy::ProtectedParent) || fixture_ancestor || fixture_parent;
        let privileged_owner = matches!(owner.as_str(), "S-1-5-18" | "S-1-5-32-544");
        ensure!(
            owner == user && !(fixture_parent && privileged_owner)
                || !fixture_parent && (parent || library) && privileged_owner
                || (fixture_ancestor || library) && owner == TRUSTED_INSTALLER,
            "private object has a foreign owner"
        );
        // SAFETY: GetSecurityInfo returned a nonnull ACL in the live descriptor.
        let count = unsafe { (*dacl).AceCount };
        let secret = matches!(policy, Policy::SecretFile);
        if secret {
            let (mut control, mut revision) = (0, 0);
            // SAFETY: the OS allocation is live and both output scalars are writable.
            ensure!(
                unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) }
                    != 0
                    && control & (SE_DACL_PRESENT | SE_DACL_PROTECTED)
                        == SE_DACL_PRESENT | SE_DACL_PROTECTED
                    && count == 1,
                "secret file needs a protected owner-only DACL"
            );
        }
        for index in 0..u32::from(count) {
            let mut ace = std::ptr::null_mut();
            // SAFETY: index is inside the native ACL; output pointer lives here.
            ensure!(
                unsafe { GetAce(dacl, index, &mut ace) } != 0 && !ace.is_null(),
                "invalid private ACL"
            );
            // SAFETY: successful GetAce returns an ACE with a valid header.
            let header = unsafe { &*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
            if !secret && header.AceType == ACCESS_DENIED_ACE_TYPE as u8 {
                continue;
            }
            ensure!(
                header.AceType == ACCESS_ALLOWED_ACE_TYPE as u8
                    && header.AceSize as usize >= mem::size_of::<ACCESS_ALLOWED_ACE>(),
                "unsupported private ACL entry"
            );
            // SAFETY: native ACE type and minimum layout were checked above.
            let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
            let principal = sid_string(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast())?;
            if secret {
                ensure!(
                    header.AceFlags == 0 && allowed.Mask != 0 && principal == user,
                    "secret file has an inherited or foreign ACL entry"
                );
            } else if parent || library {
                // Ancestor checks protect existing names. Inherit-only rights
                // cannot change these names, and additions cannot replace
                // their entries. The actual fixture parent uses the full mask.
                const INHERIT_ONLY: u8 = 0x08;
                if (fixture_ancestor || library)
                    && (header.AceFlags & INHERIT_ONLY != 0 || principal == TRUSTED_INSTALLER)
                {
                    continue;
                }
                let mask = if fixture_ancestor {
                    const ADD_FILE_OR_DIRECTORY: u32 = 0x06;
                    allowed.Mask & !ADD_FILE_OR_DIRECTORY
                } else {
                    allowed.Mask
                };
                ensure!(
                    !crate::endpoint::foreign_write_grant(&principal, &user, mask),
                    "parent grants foreign mutation"
                );
            } else {
                ensure!(
                    allowed.Mask == 0
                        || principal == user
                        || matches!(principal.as_str(), "S-1-5-18" | "S-1-5-32-544"),
                    "private object grants foreign access"
                );
            }
        }
        Ok(())
    }
}

/// A Darwin extended ACL can grant access independently of the mode bits.
#[cfg(target_os = "macos")]
pub(crate) fn require_no_extended_acl(file: &File) -> Result<()> {
    use std::{ffi::c_void, os::fd::AsRawFd};
    unsafe extern "C" {
        fn acl_get_fd(fd: libc::c_int) -> *mut c_void;
        fn acl_free(acl: *mut c_void) -> libc::c_int;
    }
    // SAFETY: __error returns the calling thread's errno slot and the file
    // remains open. Clear errno so only this lookup can report ENOENT.
    let acl = unsafe {
        *libc::__error() = 0;
        acl_get_fd(file.as_raw_fd())
    };
    if acl.is_null() {
        let error = std::io::Error::last_os_error();
        ensure!(
            error.raw_os_error() == Some(libc::ENOENT),
            "cannot prove the absence of an extended ACL"
        );
        return Ok(());
    }
    // SAFETY: libSystem documents 1 as the special ACL removal sentinel.
    if acl.addr() != 1 {
        unsafe { acl_free(acl) };
    }
    anyhow::bail!("secret path has an extended ACL")
}

#[cfg(test)]
mod tests;

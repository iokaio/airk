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
    Unshared,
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

/// A directory or a regular file of this account, or of the system, that no
/// other account may change. Others may read it. On Linux the account's own
/// private group may write, because common systems allow that by default.
pub fn require_unshared_handle(file: &File) -> Result<()> {
    require(file, Policy::Unshared)
}

/// `private_group` is asked only for a group that may write.
#[cfg(any(unix, test))]
fn require_unshared_mode(
    owner: u32,
    user: u32,
    mode: u32,
    private_group: impl FnOnce() -> Result<bool>,
) -> Result<()> {
    ensure!(owner == user || owner == 0, "it belongs to another account");
    ensure!(mode & 0o002 == 0, "every account can change it");
    ensure!(
        mode & 0o020 == 0 || private_group()?,
        "a group of accounts can change it"
    );
    Ok(())
}

/// With an access ACL the group bits of the mode are only its mask, and the
/// ACL can name other accounts.
#[cfg(target_os = "linux")]
fn has_access_acl(file: &File) -> Result<bool> {
    use std::os::fd::AsRawFd;
    // SAFETY: live fd, terminated name, and a size query without a buffer.
    let size = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            c"system.posix_acl_access".as_ptr(),
            std::ptr::null_mut(),
            0,
        )
    };
    if size >= 0 {
        return Ok(true);
    }
    let error = std::io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENODATA | libc::EOPNOTSUPP) => Ok(false),
        _ => Err(error.into()),
    }
}

/// Whether an access list says more than the mode bits, so that a copy of the
/// bits would lose it.
#[cfg(unix)]
pub(crate) fn has_extended_access(file: &File) -> Result<bool> {
    #[cfg(target_os = "linux")]
    {
        has_access_acl(file)
    }
    #[cfg(target_os = "macos")]
    {
        Ok(require_no_extended_acl(file).is_err())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = file;
        Ok(false)
    }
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
            Policy::Unshared => metadata.is_dir() || metadata.is_file(),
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
            Policy::Unshared => {
                require_unshared_mode(metadata.uid(), user, mode, || {
                    #[cfg(target_os = "linux")]
                    {
                        Ok(!has_access_acl(file)?
                            && airk_process::user_folders::is_private_group(metadata.gid())?)
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        Ok(false)
                    }
                })?;
                #[cfg(target_os = "macos")]
                require_no_granting_acl(file)?;
            }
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
        windows::require(policy, || windows::read_security(file))
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::endpoint::platform::sid_string;
    use airk_process::windows_owner::CurrentTokenOwner;
    use std::{ffi::c_void, io, mem, os::windows::io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            ACCESS_ALLOWED_ACE, ACL,
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorControl,
            OWNER_SECURITY_INFORMATION, PSID, SE_DACL_PRESENT, SE_DACL_PROTECTED,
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

    const SYSTEM: &str = "S-1-5-18";
    const ADMINISTRATORS: &str = "S-1-5-32-544";

    pub(super) struct SecurityDescriptor {
        allocation: Allocation,
        owner: PSID,
        dacl: *mut ACL,
    }

    pub(super) fn read_security(file: &File) -> Result<SecurityDescriptor> {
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
        Ok(SecurityDescriptor {
            allocation: Allocation(descriptor),
            owner,
            dacl,
        })
    }

    #[cfg(test)]
    impl SecurityDescriptor {
        pub(super) fn from_sddl(text: &str) -> Result<Self> {
            use windows_sys::Win32::Security::{
                Authorization::{
                    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
                },
                GetSecurityDescriptorDacl, GetSecurityDescriptorOwner,
            };

            let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
            let mut descriptor = std::ptr::null_mut();
            // SAFETY: the fixture text is terminated and the descriptor output is writable.
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide.as_ptr(),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            let allocation = Allocation(descriptor);
            let (mut owner, mut dacl) = (std::ptr::null_mut(), std::ptr::null_mut());
            let (mut owner_defaulted, mut dacl_present, mut dacl_defaulted) = (0, 0, 0);
            // SAFETY: the fixture allocation and writable outputs remain live for both queries.
            ensure!(
                unsafe {
                    GetSecurityDescriptorOwner(descriptor, &mut owner, &mut owner_defaulted) != 0
                        && GetSecurityDescriptorDacl(
                            descriptor,
                            &mut dacl_present,
                            &mut dacl,
                            &mut dacl_defaulted,
                        ) != 0
                } && dacl_present != 0,
                "fixture owner or DACL unavailable"
            );
            Ok(Self {
                allocation,
                owner,
                dacl,
            })
        }
    }

    pub(super) fn require(
        policy: Policy,
        read_security: impl FnOnce() -> Result<SecurityDescriptor>,
    ) -> Result<()> {
        let token = CurrentTokenOwner::read()?;
        let user = sid_string(token.user_sid())?;
        let security = read_security()?;
        let (owner, dacl) = (security.owner, security.dacl);
        ensure!(
            !owner.is_null() && !dacl.is_null(),
            "private object has unrestricted security"
        );
        // SAFETY: owner points into the live security descriptor.
        let owned_by_token = unsafe { token.owns(owner) };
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
        let parent = matches!(policy, Policy::ProtectedParent | Policy::Unshared)
            || fixture_ancestor
            || fixture_parent;
        let privileged_owner = matches!(owner.as_str(), SYSTEM | ADMINISTRATORS);
        let trusted_ancestor = !fixture_parent && parent && privileged_owner
            || fixture_ancestor && owner == TRUSTED_INSTALLER;
        ensure!(
            trusted_ancestor || (owned_by_token && !(fixture_parent && owner == SYSTEM)),
            "private object has a foreign owner"
        );
        // SAFETY: GetSecurityInfo returned a nonnull ACL in the live descriptor.
        let count = unsafe { (*dacl).AceCount };
        let secret = matches!(policy, Policy::SecretFile);
        if secret {
            let (mut control, mut revision) = (0, 0);
            // SAFETY: the OS allocation is live and both output scalars are writable.
            ensure!(
                unsafe {
                    GetSecurityDescriptorControl(security.allocation.0, &mut control, &mut revision)
                } != 0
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
            } else if parent {
                // Ancestor checks protect existing names. Inherit-only rights
                // cannot change these names, and additions cannot replace
                // their entries. The actual fixture parent uses the full mask.
                let mut mask = allowed.Mask;
                if fixture_ancestor {
                    const INHERIT_ONLY: u8 = 0x08;
                    const ADD_FILE_OR_DIRECTORY: u32 = 0x06;
                    if header.AceFlags & INHERIT_ONLY != 0 || principal == TRUSTED_INSTALLER {
                        continue;
                    }
                    mask &= !ADD_FILE_OR_DIRECTORY;
                }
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
    require_darwin_acl(file, false)
}

/// A deny-only ACL, such as the default home-directory delete protection,
/// does not provide any access beyond the mode bits.
#[cfg(target_os = "macos")]
pub fn require_no_granting_acl(file: &File) -> Result<()> {
    require_darwin_acl(file, true)
}

#[cfg(target_os = "macos")]
fn require_darwin_acl(file: &File, allow_denies: bool) -> Result<()> {
    use std::{ffi::c_void, os::fd::AsRawFd};
    unsafe extern "C" {
        fn acl_get_fd(fd: libc::c_int) -> *mut c_void;
        fn acl_free(acl: *mut c_void) -> libc::c_int;
        fn acl_valid(acl: *mut c_void) -> libc::c_int;
        fn acl_get_entry(acl: *mut c_void, id: libc::c_int, entry: *mut *mut c_void)
        -> libc::c_int;
        fn acl_get_tag_type(entry: *mut c_void, tag: *mut libc::c_int) -> libc::c_int;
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
    ensure!(acl.addr() != 1, "cannot inspect ACL removal sentinel");
    let checked = (|| -> Result<()> {
        ensure!(allow_denies, "secret path has an extended ACL");
        const FIRST_ENTRY: libc::c_int = 0;
        const NEXT_ENTRY: libc::c_int = -1;
        const EXTENDED_DENY: libc::c_int = 2;
        // SAFETY: the ACL was returned by acl_get_fd and is freed below.
        ensure!(unsafe { acl_valid(acl) } == 0, "malformed extended ACL");
        let mut selector = FIRST_ENTRY;
        loop {
            let mut entry = std::ptr::null_mut();
            // SAFETY: the ACL and writeable entry slot are live.
            if unsafe { acl_get_entry(acl, selector, &mut entry) } != 0 {
                let error = std::io::Error::last_os_error();
                // On Darwin, EINVAL marks the end of a validated ACL.
                ensure!(
                    error.raw_os_error() == Some(libc::EINVAL),
                    "cannot read extended ACL"
                );
                return Ok(());
            }
            let mut tag = 0;
            // SAFETY: a successful entry lookup borrows the live ACL.
            ensure!(
                unsafe { acl_get_tag_type(entry, &mut tag) } == 0 && tag == EXTENDED_DENY,
                "recovery path has a granting ACL"
            );
            selector = NEXT_ENTRY;
        }
    })();
    // SAFETY: this allocation came from acl_get_fd, and no borrowed entry survives.
    unsafe { acl_free(acl) };
    checked
}

#[cfg(test)]
mod tests;

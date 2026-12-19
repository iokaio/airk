// SPDX-License-Identifier: Apache-2.0
//! Windows project-edit handles and admission. The IPC privacy policy is separate.
use super::*;
use airk_process::{directory::validate_child_name, windows_owner::CurrentTokenOwner};
use std::{
    ffi::c_void,
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::MetadataExt,
        io::{AsRawHandle, FromRawHandle},
    },
    ptr::{null, null_mut},
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN,
            FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
        },
    },
    Win32::{
        Foundation::{
            GENERIC_ALL, LocalFree, OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE, RtlNtStatusToDosError,
            UNICODE_STRING,
        },
        Security::{
            ACCESS_ALLOWED_ACE, ACL,
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
                GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
            },
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorLength,
            INHERIT_ONLY_ACE, IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSID,
            WinBuiltinAdministratorsSid, WinLocalSystemSid,
        },
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_DELETE_CHILD, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_LIST_DIRECTORY,
            FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            GetFileInformationByHandle, READ_CONTROL, SYNCHRONIZE, WRITE_DAC, WRITE_OWNER,
        },
        System::{
            IO::IO_STATUS_BLOCK,
            SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE},
        },
    },
};

const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
const DIRECTORY_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;
const DIRECTORY_ACCESS: u32 = FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL;
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

struct LocalAllocation(*mut c_void);
impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: Windows allocated this buffer with LocalAlloc.
        unsafe { LocalFree(self.0) };
    }
}

fn private_descriptor(inherit: bool) -> io::Result<LocalAllocation> {
    let user = airk_ipc::endpoint::current_user().map_err(io::Error::other)?;
    let flags = if inherit { "OICI" } else { "" };
    parse_descriptor(&format!("O:{user}D:P(A;{flags};FA;;;{user})"))
}

fn parse_descriptor(text: &str) -> io::Result<LocalAllocation> {
    let sddl: Vec<_> = text.encode_utf16().chain([0]).collect();
    let mut descriptor = null_mut();
    // SAFETY: terminated SDDL input and a writable descriptor pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(LocalAllocation(descriptor))
}

fn open_relative(
    parent: &File,
    name: &OsStr,
    access: u32,
    share: u32,
    directory: bool,
    create: bool,
) -> io::Result<File> {
    validate_child_name(name)?;
    let mut encoded: Vec<_> = name.encode_wide().collect();
    let length = u16::try_from(encoded.len().saturating_mul(2))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NTFS filename exceeds bound"))?;
    let native_name = UNICODE_STRING {
        Length: length,
        MaximumLength: length,
        Buffer: encoded.as_mut_ptr(),
    };
    let descriptor = create.then(|| private_descriptor(directory)).transpose()?;
    let attributes = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle().cast(),
        ObjectName: &native_name,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        SecurityDescriptor: descriptor
            .as_ref()
            .map_or(null(), |allocation| allocation.0.cast()),
        SecurityQualityOfService: null(),
    };
    let kind = if directory {
        FILE_DIRECTORY_FILE
    } else {
        FILE_NON_DIRECTORY_FILE
    };
    let mut raw = null_mut();
    let mut status_block = IO_STATUS_BLOCK::default();
    // SAFETY: the directory handle, name, optional creation-only descriptor and outputs
    // remain live. The single component is parsed relative to the exact directory handle.
    let status = unsafe {
        NtCreateFile(
            &mut raw,
            access | SYNCHRONIZE,
            &attributes,
            &mut status_block,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            if create { FILE_CREATE } else { FILE_OPEN },
            kind | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            null(),
            0,
        )
    };
    if status < 0 {
        // SAFETY: conversion accepts any NTSTATUS.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    // SAFETY: successful synchronous NtCreateFile returned a new owned handle.
    let file = unsafe { File::from_raw_handle(raw.cast()) };
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("redirected Windows project edit object"));
    }
    Ok(file)
}

// Confirm each retained pin through its actual parent. A full-path reopen
// alone could follow a reparse point inserted on an intermediate directory.
pub(super) fn require_project_parent(parent: &OpenedDirectory, path: &Path) -> io::Result<()> {
    require_directory_policy(parent.as_file(), false)?;
    let mut child = parent.as_file();
    let mut cursor = path;
    for ancestor in parent.ancestor_files() {
        require_directory_policy(ancestor, true)?;
        let name = cursor
            .file_name()
            .ok_or_else(|| io::Error::other("project ancestry changed"))?;
        let bound = open_relative(
            ancestor,
            name,
            DIRECTORY_ACCESS,
            DIRECTORY_SHARE,
            true,
            false,
        )?;
        if platform::identity(&bound)? != platform::identity(child)? {
            return Err(io::Error::other("Windows project ancestor binding changed"));
        }
        child = ancestor;
        cursor = cursor
            .parent()
            .ok_or_else(|| io::Error::other("missing project ancestor"))?;
    }
    same_parent(parent, path)
}

pub(super) fn archive_directory(
    parent: &OpenedDirectory,
    path: &Path,
    name: &str,
) -> Result<(OpenedDirectory, PathBuf, bool)> {
    let component = OsStr::new(name);
    let (directory, created) = match open_directory(parent, component, false) {
        Ok(directory) => (directory, false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (
            open_directory(parent, component, true).map_err(recovery_copy_unavailable)?,
            true,
        ),
        Err(error) => return Err(refused(error)),
    };
    if name == ".airk" && !created {
        require_directory_policy(directory.as_file(), false).map_err(refused)?;
    } else {
        airk_ipc::endpoint::require_private_directory_handle(directory.as_file())
            .map_err(refused)?;
    }
    Ok((directory, path.join(name), created))
}

pub(super) fn open_directory(
    parent: &OpenedDirectory,
    name: &OsStr,
    create: bool,
) -> io::Result<OpenedDirectory> {
    let anchored = open_relative(
        parent.as_file(),
        name,
        DIRECTORY_ACCESS,
        DIRECTORY_SHARE,
        true,
        create,
    )?;
    let named = parent.open_child(name)?;
    if airk_process::directory::identity(&anchored)? != named.identity()? {
        return Err(io::Error::other(
            "Windows archive directory binding changed",
        ));
    }
    Ok(named)
}

pub(super) fn open_source(
    parent: &OpenedDirectory,
    name: &OsStr,
    path: &Path,
    exclusive: bool,
) -> io::Result<File> {
    let file = open_relative(
        parent.as_file(),
        name,
        FILE_GENERIC_READ | FILE_GENERIC_WRITE,
        if exclusive { 0 } else { SHARE_ALL },
        false,
        false,
    )?;
    require_single_stream(&file, path)?;
    Ok(file)
}

pub(super) fn create_private_file(
    parent: &OpenedDirectory,
    name: &str,
    path: &Path,
) -> io::Result<File> {
    let file = open_relative(
        parent.as_file(),
        OsStr::new(name),
        FILE_GENERIC_READ | FILE_GENERIC_WRITE,
        0,
        false,
        true,
    )?;
    require_single_stream(&file, path)?;
    airk_ipc::endpoint::require_private_metadata_handle(&file).map_err(io::Error::other)?;
    Ok(file)
}

pub(super) fn require_binding(
    parent: &OpenedDirectory,
    parent_path: &Path,
    name: &OsStr,
    file: &File,
) -> io::Result<()> {
    same_parent(parent, parent_path)?;
    // Attribute-only access does not participate in the NTFS data-sharing check.
    let named = open_relative(
        parent.as_file(),
        name,
        FILE_READ_ATTRIBUTES,
        SHARE_ALL,
        false,
        false,
    )?;
    if platform::identity(&named)? != platform::identity(file)? {
        return Err(io::Error::other("Windows project settings binding changed"));
    }
    Ok(())
}

pub(super) fn require_single_stream(file: &File, path: &Path) -> io::Result<()> {
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: live file handle and initialized, writable output.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.nNumberOfLinks != 1
        || !file.metadata()?.is_file()
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(io::Error::other(
            "linked, redirected or nonregular Windows project settings",
        ));
    }
    airk_process::directory::require_default_stream(path, file)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Principal {
    User,
    Machine,
    Other,
}

fn classify(sid: PSID, token: &CurrentTokenOwner, installer: PSID) -> Principal {
    // SAFETY: the caller supplies live, validated SID storage.
    unsafe {
        if EqualSid(sid, token.user_sid()) != 0 {
            Principal::User
        } else if IsWellKnownSid(sid, WinLocalSystemSid) != 0
            || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            || EqualSid(sid, installer) != 0
        {
            Principal::Machine
        } else {
            Principal::Other
        }
    }
}

fn require_owner(principal: Principal, ancestor: bool) -> io::Result<()> {
    if principal == Principal::User || ancestor && principal == Principal::Machine {
        Ok(())
    } else {
        Err(io::Error::other(
            "Windows project edit object has a foreign owner",
        ))
    }
}

fn require_grant(
    principal: Principal,
    mask: u32,
    inherit_only: bool,
    directory: bool,
) -> io::Result<()> {
    let forbidden =
        WRITE_DAC | WRITE_OWNER | GENERIC_ALL | if directory { FILE_DELETE_CHILD } else { 0 };
    if !inherit_only && principal == Principal::Other && mask & forbidden != 0 {
        return Err(io::Error::other(
            "Windows project edit object grants foreign ACL or child deletion control",
        ));
    }
    Ok(())
}

fn checked_security(file: &File, ancestor: bool, directory: bool) -> io::Result<LocalAllocation> {
    let mut descriptor = null_mut();
    // SAFETY: live READ_CONTROL handle; the returned allocation keeps owner and DACL live.
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle().cast(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let allocation = LocalAllocation(descriptor);
    inspect_access(&allocation, ancestor, directory)?;
    Ok(allocation)
}

fn inspect_access(allocation: &LocalAllocation, ancestor: bool, directory: bool) -> io::Result<()> {
    use windows_sys::Win32::Security::{GetSecurityDescriptorDacl, GetSecurityDescriptorOwner};
    let token = CurrentTokenOwner::read().map_err(io::Error::other)?;
    let installer_text: Vec<_> = TRUSTED_INSTALLER.encode_utf16().chain([0]).collect();
    let mut installer = null_mut();
    // SAFETY: constant terminated SID and writable result.
    if unsafe { ConvertStringSidToSidW(installer_text.as_ptr(), &mut installer) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let installer = LocalAllocation(installer);
    let (mut owner, mut dacl) = (null_mut(), null_mut::<ACL>());
    let (mut defaulted, mut present) = (0, 0);
    // SAFETY: both calls borrow the OS descriptor for the duration of inspection.
    if unsafe {
        GetSecurityDescriptorOwner(allocation.0, &mut owner, &mut defaulted) == 0
            || GetSecurityDescriptorDacl(allocation.0, &mut present, &mut dacl, &mut defaulted) == 0
    } {
        return Err(io::Error::last_os_error());
    }
    if owner.is_null() || present == 0 || dacl.is_null() {
        return Err(io::Error::other(
            "Windows project edit object has an unrestricted ACL",
        ));
    }
    require_owner(classify(owner, &token, installer.0), ancestor)?;
    // SAFETY: the allocation owns the returned DACL.
    for index in 0..u32::from(unsafe { (*dacl).AceCount }) {
        let mut ace = null_mut();
        // SAFETY: index is bounded by the DACL and ace is writable.
        if unsafe { GetAce(dacl, index, &mut ace) } == 0 || ace.is_null() {
            return Err(io::Error::other("cannot inspect Windows project edit ACL"));
        }
        // SAFETY: successful GetAce returns a native ACE header.
        let header = unsafe { &*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
        if u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0
            || u32::from(header.AceType) == ACCESS_DENIED_ACE_TYPE
        {
            continue;
        }
        if u32::from(header.AceType) != ACCESS_ALLOWED_ACE_TYPE
            || usize::from(header.AceSize) < std::mem::size_of::<ACCESS_ALLOWED_ACE>() + 4
        {
            return Err(io::Error::other(
                "unsupported Windows project edit ACL entry",
            ));
        }
        // SAFETY: type and minimum size were checked; the OS supplied a valid ACL and SID.
        let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
        require_grant(
            classify(
                std::ptr::addr_of!(allowed.SidStart).cast_mut().cast(),
                &token,
                installer.0,
            ),
            allowed.Mask,
            false,
            directory,
        )?;
    }
    Ok(())
}

fn require_directory_policy(file: &File, ancestor: bool) -> io::Result<()> {
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(
            "redirected Windows project edit directory",
        ));
    }
    checked_security(file, ancestor, true).map(drop)
}

pub(super) fn source_security(file: &File) -> io::Result<Vec<u8>> {
    let security = checked_security(file, false, false)?;
    // SAFETY: GetSecurityInfo returned the live self-relative descriptor and its extent.
    let length = unsafe { GetSecurityDescriptorLength(security.0) } as usize;
    if length == 0 || length > 128 * 1024 {
        return Err(io::Error::other(
            "Windows project settings security descriptor exceeds bound",
        ));
    }
    // SAFETY: the self-relative descriptor allocation remains live for the copy.
    Ok(unsafe { std::slice::from_raw_parts(security.0.cast::<u8>(), length) }.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_shared_windows_parses_inherited_and_unresolved_sids_without_granting_access() {
        let user = airk_ipc::endpoint::current_user().unwrap();
        // Synthetic group and orphaned SIDs. Never attach this descriptor to a file.
        let grants = format!(
            "D:AI(A;OICIID;FA;;;{user})(A;OICIID;0x1301bf;;;AU)(A;OICI;0x1301bf;;;S-1-5-21-1-2-3-1001)(A;ID;0x1301bf;;;S-1-5-21-4-5-6-1002)(A;OICIID;0x1200a9;;;BU)"
        );
        for directory in [false, true] {
            let shared = parse_descriptor(&format!("O:{user}{grants}")).unwrap();
            inspect_access(&shared, false, directory).unwrap();
            let foreign = parse_descriptor(&format!("O:S-1-5-21-1-2-3-1001{grants}")).unwrap();
            assert!(inspect_access(&foreign, false, directory).is_err());
            let control = parse_descriptor(&format!("O:{user}{grants}(A;ID;WD;;;AU)")).unwrap();
            assert!(inspect_access(&control, false, directory).is_err());
        }
    }

    #[test]
    fn config_shared_windows_policy_allows_modify_but_refuses_foreign_control() {
        // Model grants without changing ACLs on the fixture or invoking another account.
        const MODIFY: u32 = 0x0013_01bf;
        const READ_EXECUTE: u32 = 0x0012_00a9;
        for directory in [false, true] {
            assert!(require_grant(Principal::Other, MODIFY, false, directory).is_ok());
            assert!(require_grant(Principal::Other, READ_EXECUTE, false, directory).is_ok());
            assert!(require_grant(Principal::Other, WRITE_DAC, false, directory).is_err());
            assert!(require_grant(Principal::Other, WRITE_OWNER, false, directory).is_err());
            assert!(require_grant(Principal::Other, GENERIC_ALL, false, directory).is_err());
            assert!(require_grant(Principal::Other, GENERIC_ALL, true, directory).is_ok());
            assert!(require_grant(Principal::User, GENERIC_ALL, false, directory).is_ok());
        }
        assert!(require_grant(Principal::Other, FILE_DELETE_CHILD, false, true).is_err());
        assert!(require_owner(Principal::Other, true).is_err());
        assert!(require_owner(Principal::Other, false).is_err());
        assert!(require_owner(Principal::Machine, true).is_ok());
        assert!(require_owner(Principal::Machine, false).is_err());
    }
}

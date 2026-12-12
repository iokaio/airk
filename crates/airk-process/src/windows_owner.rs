// SPDX-License-Identifier: Apache-2.0
//! Windows file-owner identity from the current process token.
use anyhow::{Result, ensure};
use std::{
    fs::File,
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
        EqualSid, GetTokenInformation, IsValidSid, OWNER_SECURITY_INFORMATION, PSID,
        TOKEN_INFORMATION_CLASS, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER, TokenOwner, TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// The account SID and default owner SID queried from the same primary token.
pub struct CurrentTokenOwner {
    user: Box<[usize; 64]>,
    default_owner: Box<[usize; 64]>,
}

impl CurrentTokenOwner {
    pub fn read() -> Result<Self> {
        let mut token = null_mut();
        // SAFETY: current process pseudo-handle and a writable token output.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: success returns one owned token handle.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        Self::query(|class, minimum| token_information(&token, class, minimum))
    }

    fn query(
        mut read: impl FnMut(TOKEN_INFORMATION_CLASS, usize) -> Result<Box<[usize; 64]>>,
    ) -> Result<Self> {
        Ok(Self {
            user: read(TokenUser, mem::size_of::<TOKEN_USER>())?,
            default_owner: read(TokenOwner, mem::size_of::<TOKEN_OWNER>())?,
        })
    }

    /// The token user SID for ACL rules that require an explicit account grant.
    /// The pointer is read-only and borrows this observation.
    pub fn user_sid(&self) -> PSID {
        // SAFETY: TokenUser populated this aligned allocation, which owns the SID.
        unsafe { (*self.user.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }

    /// Accept the user SID or the token's default owner SID.
    ///
    /// # Safety
    /// A nonnull `owner` must point to a readable SID in a live native buffer.
    pub unsafe fn owns(&self, owner: PSID) -> bool {
        // SAFETY: TokenOwner populated this aligned allocation, which owns the SID.
        let default_owner = unsafe { (*self.default_owner.as_ptr().cast::<TOKEN_OWNER>()).Owner };
        // SAFETY: the file owner is borrowed from the caller, and the two token SIDs from self.
        unsafe { owner_matches(owner, self.user_sid(), default_owner) }
    }
}

fn token_information(
    token: &OwnedHandle,
    class: TOKEN_INFORMATION_CLASS,
    minimum: usize,
) -> Result<Box<[usize; 64]>> {
    let mut storage = Box::new([0usize; 64]);
    let mut returned = 0;
    // SAFETY: aligned, stable storage exceeds either token header plus the largest SID.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            class,
            storage.as_mut_ptr().cast(),
            mem::size_of_val(storage.as_ref()) as u32,
            &mut returned,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    ensure!(
        returned as usize >= minimum,
        "truncated native token owner information"
    );
    Ok(storage)
}

unsafe fn owner_matches(owner: PSID, user: PSID, default_owner: PSID) -> bool {
    // SAFETY: the caller supplies live native SID storage. Validate before comparing.
    unsafe {
        !owner.is_null()
            && IsValidSid(owner) != 0
            && (EqualSid(owner, user) != 0 || EqualSid(owner, default_owner) != 0)
    }
}

/// Check only the owner of the opened file or directory. Callers enforce the
/// applicable type, ACL, identity and alias rules.
pub fn file_owned_by_current_token(file: &File) -> Result<bool> {
    let (mut owner, mut descriptor) = (null_mut(), null_mut());
    // SAFETY: the file handle and writable outputs are valid throughout the call.
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }
    let _descriptor = LocalAllocation(descriptor);
    // SAFETY: the security descriptor owns the file SID until it is freed.
    Ok(unsafe { CurrentTokenOwner::read()?.owns(owner) })
}

struct LocalAllocation(*mut std::ffi::c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: successful native security queries return a LocalAlloc allocation.
        unsafe { LocalFree(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;

    fn sid(text: &str) -> LocalAllocation {
        let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
        let mut sid = null_mut();
        // SAFETY: terminated text and writable output remain live during conversion.
        assert_ne!(
            unsafe { ConvertStringSidToSidW(wide.as_ptr(), &mut sid) },
            0
        );
        LocalAllocation(sid)
    }

    #[test]
    fn windows_file_owner_refuses_missing_or_invalid_sid() -> Result<()> {
        let token = CurrentTokenOwner::read()?;
        // This aligned buffer has enough space for a SID and an invalid revision.
        let mut invalid = [0u32; 17];
        invalid[0] = 0xff;
        // SAFETY: the owner is null or points to the live, aligned fixture buffer.
        unsafe {
            assert!(!token.owns(null_mut()));
            assert!(!token.owns(invalid.as_mut_ptr().cast()));
        }
        Ok(())
    }

    #[test]
    fn windows_file_owner_refuses_when_default_owner_is_unavailable() -> Result<()> {
        let mut user = Some(CurrentTokenOwner::read()?.user);
        let denied = io::ErrorKind::PermissionDenied;
        let result = CurrentTokenOwner::query(|class, _| {
            if class == TokenUser {
                return Ok(user.take().expect("query the token user once"));
            }
            assert_eq!(class, TokenOwner);
            Err(io::Error::from(denied).into())
        });
        let error = result
            .err()
            .expect("owner verification requires TokenOwner");
        assert_eq!(error.downcast_ref::<io::Error>().unwrap().kind(), denied);
        Ok(())
    }

    #[test]
    fn windows_file_owner_requires_the_token_user_or_default_owner() {
        let user = sid("S-1-5-21-1-2-3-1001");
        let builtin_administrator = sid("S-1-5-21-1-2-3-500");
        let administrators = sid("S-1-5-32-544");
        let another_group = sid("S-1-5-21-1-2-3-2000");
        let another_user = sid("S-1-5-21-1-2-3-1002");
        for (account, default_owner, file_owner, expected) in [
            (&user, &user, &user, true),
            (&user, &administrators, &user, true),
            (&user, &administrators, &administrators, true),
            (
                &builtin_administrator,
                &administrators,
                &administrators,
                true,
            ),
            (
                &builtin_administrator,
                &administrators,
                &builtin_administrator,
                true,
            ),
            (&user, &user, &administrators, false),
            (&user, &administrators, &another_group, false),
            (&user, &another_group, &administrators, false),
            (&user, &another_group, &another_group, true),
            (&user, &administrators, &another_user, false),
        ] {
            // SAFETY: each allocation owns the SID used for this call.
            assert_eq!(
                unsafe { owner_matches(file_owner.0, account.0, default_owner.0) },
                expected
            );
        }
    }
}

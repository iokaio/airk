// SPDX-License-Identifier: Apache-2.0
//! Links and access lists for the cases of the settings files.
use std::path::Path;

/// A new private folder without a link in its path. The temporary folder of
/// macOS is behind one.
pub fn folder() -> tempfile::TempDir {
    #[cfg(unix)]
    let parent = std::env::temp_dir().canonicalize().unwrap();
    #[cfg(windows)]
    let parent = std::env::temp_dir();
    tempfile::tempdir_in(parent).unwrap()
}

/// A link to a folder, of the kind that needs no privilege.
pub fn link(target: &Path, at: &Path) {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(at)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at).unwrap();
}

/// Give the folder the ordinary rights of a team folder: everyone who signed
/// in to this computer, and its users, may change what is in it.
#[cfg(windows)]
pub fn share(folder: &Path) {
    set_access(folder, "(A;OICI;0x1301bf;;;AU)(A;OICI;0x1301bf;;;BU)");
}

/// This account and the system have every right; `others` get theirs.
#[cfg(windows)]
pub fn set_access(path: &Path, others: &str) {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
                SE_FILE_OBJECT, SetNamedSecurityInfoW,
            },
            DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl,
        },
    };
    let user = crate::endpoint::current_user().unwrap();
    let flags = if path.is_dir() { "OICI" } else { "" };
    let text = format!("D:(A;{flags};FA;;;{user})(A;{flags};FA;;;SY){others}");
    let (text, path) = (wide(text.as_ref()), wide(path.as_os_str()));
    let mut descriptor = std::ptr::null_mut();
    let (mut present, mut defaulted, mut entries) = (0, 0, std::ptr::null_mut());
    // SAFETY: terminated texts and live outputs; the descriptor that Windows
    // allocated is freed once.
    unsafe {
        assert_ne!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            ),
            0
        );
        assert_ne!(
            GetSecurityDescriptorDacl(descriptor, &mut present, &mut entries, &mut defaulted),
            0
        );
        // As the Explorer does it, so that files in a folder inherit.
        let status = SetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            entries,
            std::ptr::null_mut(),
        );
        LocalFree(descriptor);
        assert_eq!(status, 0);
    }
}

/// The access list as Windows writes it as text, without the mark `AI`, which
/// only says how inherited entries came about.
#[cfg(windows)]
pub fn access(path: &Path) -> String {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertSecurityDescriptorToStringSecurityDescriptorW, SDDL_REVISION_1,
            },
            DACL_SECURITY_INFORMATION, GetFileSecurityW,
        },
    };
    let path = wide(path.as_os_str());
    let mut buffer = vec![0_u8; 64 * 1024];
    let (mut needed, mut text, mut length) = (0, std::ptr::null_mut(), 0);
    // SAFETY: a terminated path and a buffer of the length given; the text
    // that Windows allocated is copied and then freed once.
    unsafe {
        assert_ne!(
            GetFileSecurityW(
                path.as_ptr(),
                DACL_SECURITY_INFORMATION,
                buffer.as_mut_ptr().cast(),
                buffer.len().try_into().unwrap(),
                &mut needed,
            ),
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        assert_ne!(
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                buffer.as_ptr().cast_mut().cast(),
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                &mut length,
            ),
            0
        );
        let found = String::from_utf16_lossy(std::slice::from_raw_parts(text, length as usize));
        LocalFree(text.cast());
        found.trim_end_matches('\0').replacen("D:AI", "D:", 1)
    }
}

#[cfg(windows)]
fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().chain([0]).collect()
}

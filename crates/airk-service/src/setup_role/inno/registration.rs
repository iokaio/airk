// SPDX-License-Identifier: Apache-2.0
//! Windows HKCU uninstall registration proof for F3 recovery (Decision 198).
//! Read-only inspection: never mutates the registry; Inno removes `AppKey`
//! only after re-verifying under the wrapper lease.
pub(in crate::setup_role) use airk_installer::path_absence::PathProbe;
use airk_installer::path_absence::probe_windows_path;
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
    System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegEnumKeyExW,
        RegOpenKeyExW, RegQueryValueExW,
    },
};

pub(in crate::setup_role) const APP_KEY_SUBPATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1";
pub(in crate::setup_role) const APP_KEY_FULL: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1";

const MAX_VALUE_CHARS: usize = 4096;
const MAX_SUBKEYS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::setup_role) struct RawRegistration {
    pub display_name: Option<String>,
    pub publisher: Option<String>,
    pub app_path: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub subkeys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::setup_role) enum RegistrationOutcome {
    Absent,
    Orphaned {
        program: PathBuf,
        uninstaller: PathBuf,
    },
    Refused {
        code: &'static str,
        message: String,
    },
}

struct OpenKey(HKEY);

impl Drop for OpenKey {
    fn drop(&mut self) {
        // SAFETY: `self.0` was opened by `RegOpenKeyExW` and is closed once on drop.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn query_string_value(key: HKEY, name: &str) -> std::io::Result<Option<String>> {
    let wide_name = wide_null(name);
    let mut kind = 0_u32;
    let mut byte_len = 0_u32;
    // SAFETY: valid open HKEY and NUL-terminated UTF-16 value name; null data pointer queries size.
    let status = unsafe {
        RegQueryValueExW(
            key,
            wide_name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return Ok(None);
    }
    let max_bytes = (MAX_VALUE_CHARS * 2) as u32;
    if byte_len > max_bytes || !byte_len.is_multiple_of(2) {
        return Err(std::io::Error::other(format!(
            "registry value {name} exceeds bound"
        )));
    }
    let mut buf = vec![0_u16; (byte_len / 2) as usize];
    let mut actual_len = byte_len;
    // SAFETY: `buf` holds `byte_len` bytes and is valid for writing `actual_len` bytes.
    let status = unsafe {
        RegQueryValueExW(
            key,
            wide_name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            buf.as_mut_ptr().cast(),
            &mut actual_len,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    let chars = (actual_len as usize / 2).min(buf.len());
    let slice = &buf[..chars];
    let trimmed = slice.strip_suffix(&[0]).unwrap_or(slice);
    Ok(Some(String::from_utf16_lossy(trimmed)))
}

fn read_hkcu_registration() -> std::io::Result<Option<RawRegistration>> {
    let subpath = wide_null(APP_KEY_SUBPATH);
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: predefined HKEY_CURRENT_USER, NUL-terminated UTF-16 path, valid output pointer.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subpath.as_ptr(),
            0,
            KEY_READ,
            &mut handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    let key = OpenKey(handle);
    let mut subkeys = Vec::new();
    for index in 0..MAX_SUBKEYS as u32 {
        let mut name_buf = [0_u16; 260];
        let mut name_len = name_buf.len() as u32;
        // SAFETY: valid open key and properly sized UTF-16 buffer.
        let enum_status = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if enum_status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if enum_status != ERROR_SUCCESS {
            return Err(std::io::Error::from_raw_os_error(enum_status as i32));
        }
        subkeys.push(String::from_utf16_lossy(&name_buf[..name_len as usize]));
    }
    Ok(Some(RawRegistration {
        display_name: query_string_value(key.0, "DisplayName")?,
        publisher: query_string_value(key.0, "Publisher")?,
        app_path: query_string_value(key.0, "Inno Setup: App Path")?,
        uninstall_string: query_string_value(key.0, "UninstallString")?,
        quiet_uninstall_string: query_string_value(key.0, "QuietUninstallString")?,
        subkeys,
    }))
}

fn trim_trailing_backslash(path: &str) -> &str {
    if path.len() > 3 {
        path.trim_end_matches('\\')
    } else {
        path
    }
}

fn parse_stock_uninstaller(program: &str, command: &str, quiet: &str) -> Option<PathBuf> {
    if quiet != format!("{command} /SILENT") {
        return None;
    }
    let image = command.strip_prefix('"')?.strip_suffix('"')?;
    let path = Path::new(image);
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    if bytes.len() != 12
        || !lower.starts_with("unins")
        || !lower.ends_with(".exe")
        || !bytes[5..8].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let expected = format!("{program}\\{name}");
    if !image.eq_ignore_ascii_case(&expected) {
        return None;
    }
    Some(PathBuf::from(image))
}

fn unproven(reason: &str) -> RegistrationOutcome {
    RegistrationOutcome::Refused {
        code: "uninstall_registration_unproven",
        message: format!(
            "uninstall_registration_unproven: Setup cannot continue because the Windows uninstall entry {APP_KEY_FULL} was modified ({reason}). Setup will not remove an entry it does not recognize. Review or remove that entry in Windows Settings or Registry Editor, then run Setup again."
        ),
    }
}

pub(in crate::setup_role) fn classify(
    raw: Option<&RawRegistration>,
    probe: impl Fn(&Path) -> PathProbe,
) -> RegistrationOutcome {
    let Some(raw) = raw else {
        return RegistrationOutcome::Absent;
    };
    if !raw.subkeys.is_empty() {
        return unproven("it contains unexpected subkeys");
    }
    if raw.display_name.as_deref() != Some("AIRK Service") {
        return unproven("DisplayName is not AIRK Service");
    }
    if raw.publisher.as_deref() != Some("Ioka LLC") {
        return unproven("Publisher is not Ioka LLC");
    }
    let Some(app_path_raw) = raw.app_path.as_deref() else {
        return unproven("Inno Setup: App Path is missing");
    };
    let program_str = trim_trailing_backslash(app_path_raw);
    let program_bytes = program_str.as_bytes();
    if program_str.len() < 4
        || !program_bytes[0].is_ascii_alphabetic()
        || program_bytes[1] != b':'
        || program_bytes[2] != b'\\'
    {
        return unproven("Inno Setup: App Path is not a local folder");
    }
    let (Some(command), Some(quiet)) = (
        raw.uninstall_string.as_deref(),
        raw.quiet_uninstall_string.as_deref(),
    ) else {
        return unproven("UninstallString or QuietUninstallString is missing");
    };
    let Some(uninstaller) = parse_stock_uninstaller(program_str, command, quiet) else {
        return unproven("its uninstall command does not match the stock AIRK uninstaller");
    };
    let program = PathBuf::from(program_str);
    let program_state = probe(&program);
    let uninstaller_state = probe(&uninstaller);

    for (checked_path, state) in [
        (&program, &program_state),
        (&uninstaller, &uninstaller_state),
    ] {
        match state {
            PathProbe::DriveDisconnected { drive } => {
                return RegistrationOutcome::Refused {
                    code: "installation_drive_disconnected",
                    message: format!(
                        "installation_drive_disconnected: Setup cannot continue because the earlier AIRK folder {} is on drive {drive}, which is not connected. Reconnect drive {drive} and run Setup again. If drive {drive} no longer exists, remove the Windows uninstall entry {APP_KEY_FULL} (in Windows Settings > Apps > Installed apps, or in PowerShell: Remove-Item 'Registry::{APP_KEY_FULL}'), then run Setup again.",
                        program.display()
                    ),
                };
            }
            PathProbe::Unreadable { detail } => {
                return RegistrationOutcome::Refused {
                    code: "installation_folder_unreadable",
                    message: format!(
                        "installation_folder_unreadable: Setup cannot continue because it could not read the earlier AIRK folder {} ({detail}). Restore access or fix permissions or links on that path and run Setup again. If that path can no longer be read, remove the Windows uninstall entry {APP_KEY_FULL} (in Windows Settings > Apps > Installed apps, or in PowerShell: Remove-Item 'Registry::{APP_KEY_FULL}'), then run Setup again.",
                        checked_path.display()
                    ),
                };
            }
            PathProbe::DefinitelyMissing | PathProbe::Present => {}
        }
    }
    if uninstaller_state == PathProbe::Present {
        return RegistrationOutcome::Refused {
            code: "uninstall_registration_unproven",
            message: format!(
                "uninstall_registration_unproven: Setup cannot continue because an earlier AIRK uninstaller still exists at {}. Run that uninstaller or finish uninstalling AIRK in Windows Settings > Apps > Installed apps, then run Setup again.",
                uninstaller.display()
            ),
        };
    }
    if program_state == PathProbe::Present {
        return RegistrationOutcome::Refused {
            code: "uninstall_registration_unproven",
            message: format!(
                "uninstall_registration_unproven: Setup cannot continue because the earlier AIRK folder {} still exists without a verified AIRK installation record. Inspect or remove {}, then run Setup again.",
                program.display(),
                program.display()
            ),
        };
    }
    RegistrationOutcome::Orphaned {
        program,
        uninstaller,
    }
}

pub(in crate::setup_role) fn disclosure_sentence(program: &Path) -> String {
    format!(
        "AIRK found a leftover Windows uninstall entry for a deleted AIRK installation at {}, so Setup will replace it and remove any leftover AIRK sign-in task, PATH entry, or shortcut for that folder.\r\n",
        super::display_path(program)
    )
}

pub(in crate::setup_role) fn inspect_current() -> RegistrationOutcome {
    #[cfg(test)]
    if let Some((raw, probe_override)) = super::in_place_journey::uninstall_registration() {
        return classify(raw.as_ref(), |path| {
            probe_override
                .as_ref()
                .map_or_else(|| probe_windows_path(path), |fixed| fixed.clone())
        });
    }
    match read_hkcu_registration() {
        Ok(raw) => classify(raw.as_ref(), probe_windows_path),
        Err(error) => RegistrationOutcome::Refused {
            code: "installation_folder_unreadable",
            message: format!(
                "installation_folder_unreadable: Setup could not read the Windows uninstall entry {APP_KEY_FULL} ({error}). Check permissions on your registry profile, then run Setup again."
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stock_raw(program: &str, uninstaller_name: &str) -> RawRegistration {
        let cmd = format!("\"{program}\\{uninstaller_name}\"");
        RawRegistration {
            display_name: Some("AIRK Service".into()),
            publisher: Some("Ioka LLC".into()),
            app_path: Some(format!("{program}\\")),
            uninstall_string: Some(cmd.clone()),
            quiet_uninstall_string: Some(format!("{cmd} /SILENT")),
            subkeys: Vec::new(),
        }
    }

    #[test]
    fn stock_entry_with_both_paths_missing_is_orphaned() {
        let raw = stock_raw(
            r"C:\Users\alice\AppData\Local\AIRK Service\program",
            "unins000.exe",
        );
        let outcome = classify(Some(&raw), |_| PathProbe::DefinitelyMissing);
        assert_eq!(
            outcome,
            RegistrationOutcome::Orphaned {
                program: PathBuf::from(r"C:\Users\alice\AppData\Local\AIRK Service\program"),
                uninstaller: PathBuf::from(
                    r"C:\Users\alice\AppData\Local\AIRK Service\program\unins000.exe"
                ),
            }
        );
    }

    #[test]
    fn disconnected_drive_refuses_with_action_for_missing_drive_and_retry_succeeds() {
        let raw = stock_raw(r"E:\AIRK\program", "unins000.exe");
        let outcome = classify(Some(&raw), |_| PathProbe::DriveDisconnected {
            drive: "E:".into(),
        });
        match outcome {
            RegistrationOutcome::Refused { code, message } => {
                assert_eq!(code, "installation_drive_disconnected");
                assert!(message.contains("E:"), "{message}");
                assert!(message.contains("no longer exists"), "{message}");
                assert!(message.contains(APP_KEY_FULL), "{message}");
                assert!(message.contains("Remove-Item"), "{message}");
            }
            other => panic!("expected DriveDisconnected refusal, got {other:?}"),
        }
        // Performing the named action (removing the uninstall entry) lets Setup proceed.
        assert_eq!(
            classify(None, |_| PathProbe::DriveDisconnected {
                drive: "E:".into()
            }),
            RegistrationOutcome::Absent
        );
    }

    #[test]
    fn unreadable_junction_or_link_names_link_and_gives_working_removal_action() {
        let raw = stock_raw(
            r"C:\Users\alice\AppData\Local\AIRK Service\program",
            "unins000.exe",
        );
        for detail in [
            "path is a symbolic link or reparse point",
            r"parent C:\Users\alice\AppData\Local\AIRK Service is a symbolic link or junction",
        ] {
            let outcome = classify(Some(&raw), |_| PathProbe::Unreadable {
                detail: detail.into(),
            });
            match outcome {
                RegistrationOutcome::Refused { code, message } => {
                    assert_eq!(code, "installation_folder_unreadable");
                    assert!(message.contains(detail), "{message}");
                    assert!(message.contains(APP_KEY_FULL), "{message}");
                    assert!(message.contains("Remove-Item"), "{message}");
                }
                other => panic!("expected Unreadable refusal, got {other:?}"),
            }
        }
        // Performing the named removal action lets Setup proceed.
        assert_eq!(
            classify(None, |_| PathProbe::Unreadable {
                detail: "path is a symbolic link or reparse point".into(),
            }),
            RegistrationOutcome::Absent
        );
    }

    #[test]
    fn unreadable_folder_refuses_with_installation_folder_unreadable() {
        let raw = stock_raw(r"C:\Users\alice\AIRK\program", "unins000.exe");
        let outcome = classify(Some(&raw), |_| PathProbe::Unreadable {
            detail: "Access is denied. (os error 5)".into(),
        });
        match outcome {
            RegistrationOutcome::Refused { code, message } => {
                assert_eq!(code, "installation_folder_unreadable");
                assert!(
                    message.contains(r"C:\Users\alice\AIRK\program"),
                    "{message}"
                );
                assert!(message.contains("permissions"), "{message}");
            }
            other => panic!("expected Unreadable refusal, got {other:?}"),
        }
    }

    #[test]
    fn altered_or_populated_entries_refuse_with_uninstall_registration_unproven() {
        let base = stock_raw(r"C:\Users\alice\AIRK\program", "unins000.exe");
        let mut wrong_name = base.clone();
        wrong_name.display_name = Some("Other App".into());
        let mut wrong_pub = base.clone();
        wrong_pub.publisher = Some("Other Co".into());
        let mut altered_cmd = base.clone();
        altered_cmd.uninstall_string = Some(r#""C:\Users\alice\AIRK\program\custom.exe""#.into());
        let mut altered_quiet = base.clone();
        altered_quiet.quiet_uninstall_string =
            Some(r#""C:\Users\alice\AIRK\program\unins000.exe" /FORCE"#.into());
        let mut with_subkey = base.clone();
        with_subkey.subkeys = vec!["extra".into()];

        for case in [
            wrong_name,
            wrong_pub,
            altered_cmd,
            altered_quiet,
            with_subkey,
        ] {
            match classify(Some(&case), |_| PathProbe::DefinitelyMissing) {
                RegistrationOutcome::Refused { code, message } => {
                    assert_eq!(code, "uninstall_registration_unproven", "{message}");
                    assert!(message.contains(APP_KEY_FULL), "{message}");
                }
                other => panic!("expected Unproven refusal, got {other:?}"),
            }
        }
        // Existing uninstaller still present -> refused, advises running uninstaller.
        match classify(Some(&base), |path| {
            if path.ends_with("unins000.exe") {
                PathProbe::Present
            } else {
                PathProbe::DefinitelyMissing
            }
        }) {
            RegistrationOutcome::Refused { code, message } => {
                assert_eq!(code, "uninstall_registration_unproven", "{message}");
                assert!(message.contains("unins000.exe"), "{message}");
            }
            other => panic!("expected Unproven refusal for existing uninstaller, got {other:?}"),
        }
        // Existing program folder without record -> refused, names folder.
        match classify(Some(&base), |path| {
            if path.ends_with("program") {
                PathProbe::Present
            } else {
                PathProbe::DefinitelyMissing
            }
        }) {
            RegistrationOutcome::Refused { code, message } => {
                assert_eq!(code, "uninstall_registration_unproven", "{message}");
                assert!(
                    message.contains(r"C:\Users\alice\AIRK\program"),
                    "{message}"
                );
            }
            other => panic!("expected Unproven refusal for existing program, got {other:?}"),
        }
    }

    #[test]
    fn real_windows_path_probe_delegates_to_airk_installer_single_owner() {
        let temp = airk_host::test_support::tempdir().unwrap();
        assert_eq!(probe_windows_path(temp.path()), PathProbe::Present);
        assert_eq!(
            probe_windows_path(&temp.path().join("deleted-program")),
            PathProbe::DefinitelyMissing
        );
    }
}

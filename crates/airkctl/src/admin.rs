// SPDX-License-Identifier: Apache-2.0
//! Open or print the address of a local AIRK page.
mod launch;

use crate::{
    contract::{ErrorLine, ExitClass},
    service::Target,
};
use airk_core::{
    service::{ControlMethod, ControlResponse},
    service_http::EndpointDescriptor,
};
use airk_ipc::http_access::Opening;
use std::{ffi::OsString, path::Path};

fn failed(code: &str, message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, code, false, message)
}

/// The address of `path`. It carries no sign-in proof, so only a browser that
/// is already signed in to AIRK can use it.
pub(crate) fn address(endpoint: &EndpointDescriptor, path: &str) -> String {
    format!("http://127.0.0.1:{}{path}", endpoint.url.port())
}

/// The current loopback listener, over private native control.
pub(crate) fn endpoint<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
) -> Result<EndpointDescriptor, ErrorLine> {
    match crate::service::request(control, ControlMethod::HttpEndpoint, version)? {
        ControlResponse::HttpEndpoint {
            endpoint: Some(endpoint),
        } if endpoint.validate().is_ok() => Ok(*endpoint),
        ControlResponse::HttpEndpoint { .. } => Err(failed(
            "admin_listener_unavailable",
            "the AIRK loopback listener is unavailable",
        )),
        other => Err(crate::service::refusal(&other)),
    }
}

/// H2: `airk open` runs only in a local graphical session. `variable`
/// reads the environment (injected for tests); `needs_display` is true where
/// a desktop session is announced by `DISPLAY`/`WAYLAND_DISPLAY` (Linux and
/// other Unix desktops, not macOS or Windows).
pub fn local_desktop(
    variable: impl Fn(&str) -> Option<OsString>,
    needs_display: bool,
) -> Result<(), ErrorLine> {
    let set = |name: &str| variable(name).is_some_and(|value| !value.is_empty());
    let remote = ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .any(|name| set(name));
    let display = !needs_display || set("DISPLAY") || set("WAYLAND_DISPLAY");
    if remote || !display {
        return Err(failed(
            "admin_no_local_desktop",
            "airk open needs a local graphical session on this computer; AIRK Management opens in a local browser",
        ));
    }
    Ok(())
}

/// Open a local address with the desktop's default handler.
#[cfg(windows)]
fn browse(url: &str) -> Result<(), ErrorLine> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    // SAFETY: the URL and verb are NUL-terminated. Null optional arguments
    // select the current desktop and default URL handler.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(failed(
            "admin_open_failed",
            "The desktop could not open AIRK Management.",
        ))
    }
}

#[cfg(unix)]
fn browse(url: &str) -> Result<(), ErrorLine> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };
    let status = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|_| {
            failed(
                "admin_open_failed",
                "The browser could not be started for AIRK Management.",
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(failed(
            "admin_open_failed",
            "The desktop could not open AIRK Management.",
        ))
    }
}

/// Open `path` through a one-time entry address. `opening` is what the Workbench
/// shows first; it goes to the service and not into the address. `false` means the private
/// pipe fixture took that address instead of the desktop.
pub(crate) fn open(
    control: &Path,
    endpoint: &EndpointDescriptor,
    path: &str,
    opening: Option<&Opening>,
) -> Result<bool, ErrorLine> {
    let entry = browser_entry(control, endpoint, path, opening)?;
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    if FIXTURE_BROWSER_ENTRY.load(std::sync::atomic::Ordering::Relaxed) {
        use std::io::Write;
        let output = std::io::stdout();
        let mut output = output.lock();
        return writeln!(output, "{entry}")
            .and_then(|()| output.flush())
            .map(|()| false)
            .map_err(|_| {
                failed(
                    "admin_fixture_entry_write_failed",
                    "Could not deliver the browser fixture entry.",
                )
            });
    }
    browse(&entry).map(|()| true)
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
static FIXTURE_BROWSER_ENTRY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The debug integration client may deliver the normal one-time launch into a test pipe.
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
#[doc(hidden)]
pub fn enable_fixture_browser_entry() -> bool {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
        System::Console::{GetStdHandle, STD_OUTPUT_HANDLE},
    };
    // SAFETY: GetFileType only inspects the borrowed process standard handle.
    if unsafe { GetFileType(GetStdHandle(STD_OUTPUT_HANDLE)) } != FILE_TYPE_PIPE {
        return false;
    }
    FIXTURE_BROWSER_ENTRY.store(true, Ordering::Relaxed);
    true
}

fn browser_entry(
    control: &Path,
    endpoint: &EndpointDescriptor,
    path: &str,
    opening: Option<&Opening>,
) -> Result<String, ErrorLine> {
    local_desktop(
        |name| std::env::var_os(name),
        cfg!(all(unix, not(target_os = "macos"))),
    )?;
    launch::url(control, endpoint, path, opening)
}

/// Exercise the CLI launch proof and HTTP admission with a fixture-owned client.
#[cfg(feature = "test-support")]
pub fn browser_entry_for_fixture(
    control: &Path,
    version: &str,
    path: &str,
) -> Result<String, ErrorLine> {
    launch::url(control, &endpoint(control, version)?, path, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_needs_a_local_desktop() {
        let environment = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| OsString::from(value))
            }
        };
        assert!(local_desktop(environment(&[]), false).is_ok());
        assert!(local_desktop(environment(&[("DISPLAY", ":0")]), true).is_ok());
        assert!(local_desktop(environment(&[("WAYLAND_DISPLAY", "wayland-0")]), true).is_ok());
        for refused in [
            local_desktop(environment(&[]), true),
            local_desktop(environment(&[("DISPLAY", "")]), true),
            local_desktop(environment(&[("SSH_CONNECTION", "1 2 3 4")]), false),
            local_desktop(
                environment(&[("DISPLAY", ":0"), ("SSH_CLIENT", "1 2 3")]),
                true,
            ),
        ] {
            let error = refused.unwrap_err();
            assert_eq!(error.code, "admin_no_local_desktop");
            assert!(error.message.contains("AIRK Management"));
        }
    }
}

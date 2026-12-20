// SPDX-License-Identifier: Apache-2.0
//! Open or print the bookmark for an AIRK Management page.
mod launch;

use crate::{
    contract::{ErrorLine, ExitClass},
    service::Target,
};
use airk_core::{
    index_catalog::QueryProjectId,
    service::{ControlMethod, ControlResponse},
    service_http::EndpointDescriptor,
};
use std::{ffi::OsString, path::Path};

/// The admin pages a route may open (contracts §4.5, U97).
pub const PAGES: [&str; 12] = [
    "overview",
    "index-library",
    "activity",
    "agents",
    "storage",
    "recovery",
    "service",
    "logs",
    "usage",
    "records",
    "search",
    "help",
];

fn failed(code: &str, message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, code, false, message)
}

fn bookmark(project: Option<QueryProjectId>, page: Option<&str>) -> Result<String, ErrorLine> {
    if project.is_some() && matches!(page, Some("records")) {
        return Err(failed(
            "admin_page_requires_service",
            "open this service bookmark without a project, then choose the project on the page",
        ));
    }
    let space = project.map_or_else(|| "service".to_owned(), |id| id.to_string());
    let screen = match page {
        Some(page) if PAGES.contains(&page) => page,
        Some(page) => return Err(usage(&format!("unknown admin page: {page}"))),
        None if project.is_some() => "index-library",
        None => "overview",
    };
    Ok(format!("/admin/spaces/{space}/manage/{screen}"))
}

/// The longest prefill fragment. Windows opens addresses of up to 2,083
/// characters, and the one-time entry address takes about 100 of them.
const MAX_PREFILL: usize = 1_900;

fn usage(message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Usage, "usage", false, message)
}

/// `#index-library?<key>=<value>`, with every other character encoded. The
/// browser keeps a fragment across the entry redirect and never sends it, so
/// the value stays out of requests, launch targets and logs.
fn library_fragment(key: &str, value: &str) -> Option<String> {
    use std::fmt::Write as _;
    let mut fragment = format!("#index-library?{key}=");
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            fragment.push(char::from(byte));
        } else {
            let _ = write!(fragment, "%{byte:02X}");
        }
    }
    (fragment.len() <= MAX_PREFILL).then_some(fragment)
}

/// The longest index name the page looks for, in the page's own units.
const MAX_INDEX_NAME: usize = 512;

/// Opens one index, by its ID or by the name the page lists. The page says so
/// when no index has that name.
fn shown_index(
    project: Option<QueryProjectId>,
    page: Option<&str>,
    index: &str,
) -> Result<String, ErrorLine> {
    if page != Some("index-library") || project.is_some() {
        return Err(usage(
            "--show-index works only with --page index-library and without --project.",
        ));
    }
    if index.trim().is_empty() {
        return Err(usage("--show-index needs the name or ID of an index."));
    }
    library_fragment("index", index)
        .filter(|_| index.encode_utf16().count() <= MAX_INDEX_NAME)
        .ok_or_else(|| {
            failed(
                "admin_index_too_long",
                "This index name is too long to send to the browser. Open the page without --show-index and choose the index there.",
            )
        })
}

/// Fills in Add a folder with a folder that can be read, and starts nothing.
fn prefill(
    project: Option<QueryProjectId>,
    page: Option<&str>,
    folder: Option<&Path>,
) -> Result<String, ErrorLine> {
    let Some(folder) = folder else {
        return Ok(String::new());
    };
    if page != Some("index-library") || project.is_some() {
        return Err(usage(
            "--for-folder works only with --page index-library and without --project.",
        ));
    }
    let missing = || {
        failed(
            "admin_folder_unavailable",
            &format!("{} is not a folder that can be read.", folder.display()),
        )
    };
    // Keep the spelling the user knows on Windows, where resolving links
    // turns a mapped drive into a network share.
    let full = if cfg!(windows) {
        std::path::absolute(folder)
    } else {
        folder.canonicalize()
    }
    .map_err(|_| missing())?;
    let full: std::path::PathBuf = full.components().collect();
    if !full.is_dir() {
        return Err(missing());
    }
    let text = full.to_str().ok_or_else(|| {
        failed(
            "admin_folder_not_text",
            "This folder name is not valid Unicode. Open the page without --for-folder and choose the folder there.",
        )
    })?;
    library_fragment("root", text).ok_or_else(|| {
        failed(
            "admin_folder_too_long",
            "This folder path is too long to send to the browser. Open the page without --for-folder and choose the folder there.",
        )
    })
}

/// What the page opens with: one index, a folder to add, or nothing.
fn fragment(
    project: Option<QueryProjectId>,
    page: Option<&str>,
    folder: Option<&Path>,
    index: Option<&str>,
) -> Result<String, ErrorLine> {
    match index {
        Some(index) => shown_index(project, page, index),
        None => prefill(project, page, folder),
    }
}

/// Resolve the current loopback listener over private native control.
pub fn url<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    project: Option<QueryProjectId>,
    page: Option<&str>,
    folder: Option<&Path>,
    index: Option<&str>,
) -> Result<String, ErrorLine> {
    let path = bookmark(project, page)?;
    let fragment = fragment(project, page, folder, index)?;
    let endpoint = endpoint(control, version)?;
    Ok(clean_bookmark(&endpoint, &path, &fragment))
}

fn clean_bookmark(endpoint: &EndpointDescriptor, path: &str, fragment: &str) -> String {
    let port = endpoint.url.port();
    format!("http://127.0.0.1:{port}{path}{fragment}")
}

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

/// H2: `admin open` runs only in a local graphical session. `variable`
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

/// Open a validated local bookmark with the desktop's default handler.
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
            "The desktop could not open the AIRK Management bookmark.",
        ))
    }
}

/// Open the current bookmark and report its clean address after desktop admission.
pub fn open(
    control: &Path,
    version: &str,
    project: Option<QueryProjectId>,
    page: Option<&str>,
    folder: Option<&Path>,
    index: Option<&str>,
) -> Result<Option<String>, ErrorLine> {
    let path = bookmark(project, page)?;
    let fragment = fragment(project, page, folder, index)?;
    let endpoint = endpoint(control, version)?;
    let address = clean_bookmark(&endpoint, &path, &fragment);
    let has_options = project.is_some() || page.is_some();
    open_feedback(address, has_options, || {
        open_entry(control, &endpoint, &path, &fragment)
    })
}

fn open_feedback(
    address: String,
    has_options: bool,
    launch: impl FnOnce() -> Result<bool, ErrorLine>,
) -> Result<Option<String>, ErrorLine> {
    match launch() {
        Ok(true) => Ok(Some(address)),
        // The private pipe fixture already delivered the launch entry.
        Ok(false) => Ok(None),
        Err(mut error) => {
            if matches!(
                error.code.as_str(),
                "admin_open_failed" | "admin_no_local_desktop"
            ) {
                let hint = if has_options {
                    "Open it in a browser, or run airk admin url with the same options to print it again."
                } else {
                    "Open it in a browser, or run airk admin url to print it again."
                };
                error.message =
                    format!("Could not open AIRK Management on this desktop.\n{address}\n{hint}");
            }
            Err(error)
        }
    }
}

pub(crate) fn open_path(
    control: &Path,
    endpoint: &EndpointDescriptor,
    path: &str,
) -> Result<(), ErrorLine> {
    open_entry(control, endpoint, path, "")
        .map(|_| ())
        .map_err(|error| saved_path_feedback(error, || clean_bookmark(endpoint, path, "")))
}

/// A desktop launch error arrives after the service accepted the path.
fn saved_path_feedback(mut error: ErrorLine, address: impl FnOnce() -> String) -> ErrorLine {
    if error.code == "admin_open_failed" {
        error.message = format!(
            "Could not open the AIRK page on this desktop.\n{}\nOpen this address in a browser signed in to AIRK.",
            address()
        );
    }
    error
}

fn open_entry(
    control: &Path,
    endpoint: &EndpointDescriptor,
    path: &str,
    prefill: &str,
) -> Result<bool, ErrorLine> {
    let entry = browser_entry(control, endpoint, path)? + prefill;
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
) -> Result<String, ErrorLine> {
    local_desktop(
        |name| std::env::var_os(name),
        cfg!(all(unix, not(target_os = "macos"))),
    )?;
    launch::url(control, endpoint, path)
}

/// Exercise the CLI launch proof and HTTP admission with a fixture-owned client.
#[cfg(feature = "test-support")]
pub fn browser_entry_for_fixture(
    control: &Path,
    version: &str,
    path: &str,
) -> Result<String, ErrorLine> {
    launch::url(control, &endpoint(control, version)?, path)
}

pub(crate) fn describe_project(
    control: &Path,
    version: &str,
    project: QueryProjectId,
) -> Result<serde_json::Value, ErrorLine> {
    launch::describe_project(control, &endpoint(control, version)?, project)
}

pub(crate) fn rotate(control: &Path, version: &str) -> Result<(), ErrorLine> {
    airk_ipc::http_access::rotate(control, &endpoint(control, version)?).map_err(launch::failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_bookmarks_name_the_service_or_explicit_project() {
        assert_eq!(
            bookmark(None, None).unwrap(),
            "/admin/spaces/service/manage/overview"
        );
        assert_eq!(
            bookmark(None, Some("index-library")).unwrap(),
            "/admin/spaces/service/manage/index-library"
        );
        let project: QueryProjectId = "prj_11111111111111111111111111111111".parse().unwrap();
        assert_eq!(
            bookmark(Some(project), Some("overview")).unwrap(),
            "/admin/spaces/prj_11111111111111111111111111111111/manage/overview"
        );
    }

    #[test]
    fn service_destinations_have_no_project_manage_spelling() {
        let project = "prj_01010101010101010101010101010101".parse().unwrap();
        assert_eq!(
            bookmark(None, Some("records")).unwrap(),
            "/admin/spaces/service/manage/records"
        );
        assert_eq!(
            bookmark(Some(project), Some("records")).unwrap_err().code,
            "admin_page_requires_service"
        );
        assert_eq!(bookmark(None, Some("scoring")).unwrap_err().code, "usage");
    }

    #[test]
    fn a_folder_prefill_encodes_every_character_the_address_would_change() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        for (name, encoded) in [
            ("My Docs", "My%20Docs"),
            ("a#b", "a%23b"),
            ("a&b", "a%26b"),
            ("a%41b", "a%2541b"),
            ("a+b", "a%2Bb"),
            ("caf\u{e9} \u{6587}", "caf%C3%A9%20%E6%96%87"),
        ] {
            let folder = base.join(name);
            std::fs::create_dir(&folder).unwrap();
            let fragment = prefill(None, Some("index-library"), Some(&folder)).unwrap();
            assert!(fragment.starts_with("#index-library?root="), "{fragment}");
            let separator = if cfg!(windows) { "%5C" } else { "%2F" };
            assert!(
                fragment.ends_with(&format!("{separator}{encoded}")),
                "{fragment}"
            );
            assert!(!fragment[1..].contains(['#', '&', '+', ' ']), "{fragment}");
            let trailing = folder.join("");
            assert_eq!(
                prefill(None, Some("index-library"), Some(&trailing)).unwrap(),
                fragment
            );
        }
        assert_eq!(prefill(None, Some("overview"), None).unwrap(), "");
    }

    #[test]
    fn a_shown_index_is_encoded_and_belongs_to_the_index_library() {
        for (index, encoded) in [
            (
                "idx_47474747474747474747474747474747",
                "idx_47474747474747474747474747474747",
            ),
            ("Field Notes", "Field%20Notes"),
            ("a#b&c%41+d", "a%23b%26c%2541%2Bd"),
            ("caf\u{e9} \u{6587}", "caf%C3%A9%20%E6%96%87"),
        ] {
            assert_eq!(
                shown_index(None, Some("index-library"), index).unwrap(),
                format!("#index-library?index={encoded}")
            );
        }
        let project = "prj_01010101010101010101010101010101".parse().unwrap();
        for (project, page) in [
            (None, Some("overview")),
            (None, None),
            (Some(project), Some("index-library")),
        ] {
            let refused = shown_index(project, page, "Field Notes").unwrap_err();
            assert_eq!(refused.code, "usage");
            assert_eq!(
                refused.message,
                "--show-index works only with --page index-library and without --project."
            );
        }
        for empty in ["", "  "] {
            assert_eq!(
                shown_index(None, Some("index-library"), empty)
                    .unwrap_err()
                    .message,
                "--show-index needs the name or ID of an index."
            );
        }
        let longest = "n".repeat(512);
        assert!(shown_index(None, Some("index-library"), &longest).is_ok());
        for long in ["n".repeat(513), "\u{6587}".repeat(300)] {
            assert_eq!(
                shown_index(None, Some("index-library"), &long)
                    .unwrap_err()
                    .code,
                "admin_index_too_long"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_prefill_keeps_a_windows_drive_path() {
        assert_eq!(
            prefill(None, Some("index-library"), Some(Path::new(r"C:\"))).unwrap(),
            "#index-library?root=C%3A%5C"
        );
    }

    #[test]
    fn a_folder_prefill_refuses_other_pages_projects_and_missing_folders() {
        let root = tempfile::tempdir().unwrap();
        let project = "prj_01010101010101010101010101010101".parse().unwrap();
        for (project, page) in [
            (None, Some("overview")),
            (None, None),
            (Some(project), Some("index-library")),
        ] {
            let refused = prefill(project, page, Some(root.path())).unwrap_err();
            assert_eq!(refused.code, "usage");
            assert_eq!(
                refused.message,
                "--for-folder works only with --page index-library and without --project."
            );
        }
        let file = root.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        for unavailable in [root.path().join("absent"), file] {
            assert_eq!(
                prefill(None, Some("index-library"), Some(&unavailable))
                    .unwrap_err()
                    .code,
                "admin_folder_unavailable"
            );
        }
    }

    #[test]
    fn opening_reports_the_clean_bookmark_and_keeps_other_refusals() {
        let address = "http://127.0.0.1:49152/admin/spaces/service/manage/index-library".to_owned();
        assert_eq!(
            open_feedback(address.clone(), false, || Ok(true)).unwrap(),
            Some(address.clone())
        );
        assert_eq!(
            open_feedback(address.clone(), false, || Ok(false)).unwrap(),
            None
        );
        let rejected = open_feedback(address.clone(), false, || {
            Err(failed(
                "admin_open_failed",
                "could not start the desktop handler",
            ))
        })
        .unwrap_err();
        assert_eq!(rejected.code, "admin_open_failed");
        assert_eq!(
            rejected.message,
            "Could not open AIRK Management on this desktop.\nhttp://127.0.0.1:49152/admin/spaces/service/manage/index-library\nOpen it in a browser, or run airk admin url to print it again."
        );
        let unavailable = failed("admin_peer_refused", "The local connection was refused.");
        assert_eq!(
            open_feedback(address, false, || Err(unavailable.clone())).unwrap_err(),
            unavailable
        );
    }

    #[test]
    fn a_saved_path_launch_failure_prints_the_clean_address_after_admission() {
        let bookmark = "http://127.0.0.1:49152/admin/spaces/prj_12121212121212121212121212121212/workbench/search";
        let failure = saved_path_feedback(failed("admin_open_failed", "handler failed"), || {
            bookmark.into()
        });
        assert_eq!(failure.code, "admin_open_failed");
        assert_eq!(failure.message.lines().nth(1), Some(bookmark));
        let refused = failed("admin_launch_refused", "path was refused");
        assert_eq!(
            saved_path_feedback(refused.clone(), || panic!("refused route was not admitted")),
            refused
        );
    }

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

// SPDX-License-Identifier: Apache-2.0
//! Open or print the bookmark for an AIRK Admin space.
use crate::contract::{ErrorLine, ExitClass};
use airk_core::{
    index_catalog::QueryProjectId,
    service::{ControlMethod, ControlResponse},
};
use std::{ffi::OsString, path::Path};

/// The admin pages a route may open (contracts §4.5, U97).
pub const PAGES: [&str; 11] = [
    "overview",
    "index-library",
    "activity",
    "agents",
    "storage",
    "recovery",
    "service",
    "logs",
    "usage",
    "search",
    "help",
];

fn failed(code: &str, message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, code, false, message)
}

fn bookmark(port: u16, project: Option<QueryProjectId>, page: Option<&str>) -> String {
    let space = project.map_or_else(|| "service".to_owned(), |id| id.to_string());
    let screen = page
        .filter(|page| PAGES.contains(page))
        .unwrap_or("index-library");
    format!("http://127.0.0.1:{port}/admin/spaces/{space}/manage/{screen}")
}

/// Resolve the current loopback listener over private native control.
pub fn url(
    control: &Path,
    version: &str,
    project: Option<QueryProjectId>,
    page: Option<&str>,
) -> Result<String, ErrorLine> {
    match crate::service::request(control, ControlMethod::HttpEndpoint, version)? {
        ControlResponse::HttpEndpoint {
            endpoint: Some(endpoint),
        } if endpoint.validate().is_ok() => Ok(bookmark(endpoint.url.port(), project, page)),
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
            "airkctl admin open needs a local graphical session on this computer; AIRK Admin is not opened over SSH or port forwarding",
        ));
    }
    Ok(())
}

/// Open a validated local bookmark with the desktop's default handler.
pub(crate) fn browse(path: &Path) -> Result<(), ErrorLine> {
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", ""]).arg(path);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(path);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path);
        command
    };
    let status = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|error| {
            failed(
                "admin_open_failed",
                &format!("the browser could not be started: {error}"),
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(failed(
            "admin_open_failed",
            "the desktop could not open the AIRK Admin bookmark",
        ))
    }
}

/// Open the current bookmark in a local graphical session.
pub fn open(
    control: &Path,
    version: &str,
    project: Option<QueryProjectId>,
    page: Option<&str>,
) -> Result<(), ErrorLine> {
    local_desktop(
        |name| std::env::var_os(name),
        cfg!(all(unix, not(target_os = "macos"))),
    )?;
    browse(Path::new(&url(control, version, project, page)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_bookmarks_name_the_service_or_explicit_project() {
        assert_eq!(
            bookmark(41234, None, None),
            "http://127.0.0.1:41234/admin/spaces/service/manage/index-library"
        );
        let project: QueryProjectId = "prj_11111111111111111111111111111111".parse().unwrap();
        assert_eq!(
            bookmark(41234, Some(project), Some("overview")),
            "http://127.0.0.1:41234/admin/spaces/prj_11111111111111111111111111111111/manage/overview"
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
            assert_eq!(refused.unwrap_err().code, "admin_no_local_desktop");
        }
    }
}

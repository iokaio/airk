// SPDX-License-Identifier: Apache-2.0
//! `airk open`: AIRK in the browser. A page is one fixed address; no scope,
//! query or filter travels with it.
use super::{
    super::{Context, Located, Selection, VERSION, installed_exact},
    Answer, JsonOutput, Outcome, finish,
};
use crate::contract::{
    ErrorLine,
    reply::{CliFailure, NativeData},
};
use serde_json::json;
use std::path::{Path, PathBuf};

/// The pages that `airk open` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(in crate::cli) enum Page {
    /// Folders, groups and settings.
    Admin,
    /// Search and read in the browser.
    Workbench,
    /// Service, jobs, storage and logs.
    Diagnostics,
    /// The bundled Help.
    Help,
}

impl Page {
    const fn name(page: Option<Self>) -> &'static str {
        match page {
            None => "start",
            Some(Self::Admin) => "admin",
            Some(Self::Workbench) => "workbench",
            Some(Self::Diagnostics) => "diagnostics",
            Some(Self::Help) => "help",
        }
    }

    /// The frozen address of each page.
    const fn target(page: Option<Self>) -> &'static str {
        match page {
            None => "/admin",
            Some(Self::Admin) => "/admin/manage/folders",
            Some(Self::Workbench) => "/admin/workbench",
            Some(Self::Diagnostics) => "/admin/manage/diagnostics",
            Some(Self::Help) => "/admin/help",
        }
    }
}

#[derive(clap::Args)]
pub(in crate::cli) struct OpenCommand {
    /// The page to open (default: the start page).
    #[arg(value_enum)]
    page: Option<Page>,
    /// Print the address instead of opening it. The browser must already be signed in to AIRK.
    #[arg(long)]
    pub url: bool,
    #[command(flatten)]
    pub output: JsonOutput,
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: &OpenCommand) -> u8 {
    let outcome = serving(selection, !command.url).and_then(|control| open(&control, command));
    finish(cx, "open", command.output, outcome)
}

/// The service's control directory. `start` starts the service first when it is
/// down, as a read does; a saved Stop stays in effect and is an error.
pub(super) fn serving(selection: &Selection, start: bool) -> Result<PathBuf, CliFailure> {
    let control = match &selection.control {
        Some(control) => control.clone(),
        None => PathBuf::from(&installed_exact()?.record.locations.state),
    };
    if start {
        Located::installed(selection)?.admitted()?;
    }
    Ok(control)
}

/// `rk open`: a page of the package's own service. `--url` only looks at the
/// service as it is: `start` is not called and nothing is created.
pub(in crate::cli) fn portable(
    control: &Path,
    command: &OpenCommand,
    start: impl FnOnce() -> Result<(), ErrorLine>,
) -> Outcome {
    if !command.url {
        start()?;
    }
    open(control, command)
}

/// Open or print a page of the service at `control`.
pub(in crate::cli) fn open(control: &Path, command: &OpenCommand) -> Outcome {
    show(
        control,
        Page::name(command.page),
        Page::target(command.page),
        command.url,
    )
}

pub(super) fn show(control: &Path, page: &str, target: &str, url: bool) -> Outcome {
    let endpoint = crate::admin::endpoint(control, VERSION)?;
    let address = crate::admin::address(&endpoint, target);
    if url {
        return Answer::new(
            json!({"page": page, "target": target, "url": address}),
            address,
        );
    }
    match crate::admin::open(control, &endpoint, target) {
        Ok(shown) => Answer::new(
            json!({"page": page, "target": target, "opened": true}),
            // The fixture already wrote the one-time address to its pipe.
            if shown {
                format!("Opened: {address}")
            } else {
                String::new()
            },
        ),
        Err(line) => {
            let mut failure = CliFailure::from(line);
            if matches!(
                failure.error.code.as_str(),
                "admin_open_failed" | "admin_no_local_desktop"
            ) {
                failure.data = Some(NativeData::document(
                    json!({"page": page, "target": target, "url": address}),
                )?);
                return Err(failure.with_hint(&format!(
                    "Open {address} in a browser that is signed in to AIRK."
                )));
            }
            Err(failure)
        }
    }
}

#[cfg(test)]
mod tests;

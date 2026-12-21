// SPDX-License-Identifier: Apache-2.0
//! `airk open`: AIRK in the browser. A page is one fixed address. The scope and
//! the query of the Workbench go through the one-time sign-in of this account
//! and never stand in an address.
use super::{
    super::{Context, Located, Selection, VERSION, installed_exact, reads},
    Answer, JsonOutput, Outcome, finish,
};
use crate::contract::{
    ErrorLine,
    reads::ScopeOptions,
    reply::{CliFailure, NativeData},
};
use airk_core::evidence_read::SearchInput;
use airk_ipc::http_access::Opening;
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
    /// Search for this in the Workbench.
    #[arg(value_name = "QUERY")]
    query: Vec<String>,
    #[command(flatten)]
    scope: ScopeOptions,
    /// Print the address instead of opening it. The browser must already be signed in to AIRK.
    #[arg(long)]
    pub url: bool,
    #[command(flatten)]
    pub output: JsonOutput,
}

impl OpenCommand {
    /// What the Workbench shows first, checked before any service contact.
    pub(in crate::cli) fn opening(&self, cx: &Context) -> Result<Option<Opening>, CliFailure> {
        let query = self.query.join(" ");
        let scope = self.scope.parse()?;
        let named = scope.base.is_some() || scope.narrows();
        if !named && self.query.is_empty() {
            return Ok(None);
        }
        let refused = |message: &str| {
            CliFailure::usage("invalid_argument", message)
                .with_hint("airk open workbench --in <folder-or-group> <query>")
        };
        if self.page != Some(Page::Workbench) {
            return Err(refused(
                "Only the Workbench opens with a folder, a group or a query.",
            ));
        }
        if self.url {
            return Err(refused(
                "An address carries no folder, group or query. Leave out --url, or leave them out.",
            ));
        }
        let search = if self.query.is_empty() {
            None
        } else {
            let input: SearchInput = serde_json::from_value(json!({"query": query}))
                .map_err(|error| refused(&format!("The query is not usable: {error}.")))?;
            input
                .check_terms()
                .map_err(|_| refused("The query has too many different words."))?;
            Some(input)
        };
        let target = reads::target(cx, "open workbench", &scope)?;
        Ok(Some(Opening {
            base: Some(target.base),
            locations: target.locations,
            search,
        }))
    }
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: &OpenCommand) -> u8 {
    let outcome = command.opening(cx).and_then(|opening| {
        let control = serving(selection, !command.url)?;
        open(&control, command, opening.as_ref())
    });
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
    opening: Option<&Opening>,
    start: impl FnOnce() -> Result<(), ErrorLine>,
) -> Outcome {
    if !command.url {
        start()?;
    }
    open(control, command, opening)
}

/// Open or print a page of the service at `control`.
pub(in crate::cli) fn open(
    control: &Path,
    command: &OpenCommand,
    opening: Option<&Opening>,
) -> Outcome {
    show(
        control,
        Page::name(command.page),
        Page::target(command.page),
        command.url,
        opening,
    )
}

pub(super) fn show(
    control: &Path,
    page: &str,
    target: &str,
    url: bool,
    opening: Option<&Opening>,
) -> Outcome {
    let endpoint = crate::admin::endpoint(control, VERSION)?;
    let address = crate::admin::address(&endpoint, target);
    if url {
        return Answer::new(
            json!({"page": page, "target": target, "url": address}),
            address,
        );
    }
    match crate::admin::open(control, &endpoint, target, opening) {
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

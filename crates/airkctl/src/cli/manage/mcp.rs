// SPDX-License-Identifier: Apache-2.0
//! `airk mcp`: what other programs may read, and how they are connected.
use super::{
    super::{Context, Selection, VERSION, project_folders},
    Answer, Catalog, JsonOutput, Native, Outcome, Pages, connect as connect_service, finish,
    folder::access_text,
    service::installed_control,
    value,
};
use crate::agents::manage;
use airk_ipc::agent_clients::setup::ClientSettings;
use check::TestCommand;
use clap::Subcommand;
use serde_json::json;
use setup::{ConfigCommand, ConnectCommand, DisconnectCommand};
use std::path::{Path, PathBuf};

mod check;
mod setup;

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum McpCommand {
    /// Show the endpoint, the connected clients and the saved default scopes.
    Status {
        /// Also check the client files of this project folder (repeatable; default: the current folder).
        #[arg(long = "project-folder", value_name = "PATH")]
        projects: Vec<PathBuf>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Print the entry to add to a client's settings by hand. Changes nothing.
    Config(ConfigCommand),
    /// Add or update AIRK's entry in a client's settings, after a review.
    Connect(ConnectCommand),
    /// Remove AIRK's entries from a client's settings, after a review.
    Disconnect(DisconnectCommand),
    /// Test a client's connection the way the client uses it. Changes nothing and never starts AIRK.
    Test(TestCommand),
    /// See what MCP clients may read.
    Access {
        #[command(subcommand)]
        command: AccessCommand,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum AccessCommand {
    /// List each folder and whether MCP clients may read it.
    List {
        #[command(flatten)]
        output: JsonOutput,
    },
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: McpCommand) -> u8 {
    let settings = ClientSettings::of_process;
    let service = || connect_service(selection).map(|native| Box::new(native) as Box<dyn Native>);
    match command {
        McpCommand::Status { projects, output } => {
            let outcome = installed_control(selection)
                .and_then(|control| status(&control, project_folders(&projects)?));
            finish(cx, "mcp status", output, outcome)
        }
        McpCommand::Config(command) => setup::config(cx, &settings(), &service, command),
        McpCommand::Connect(command) => setup::connect(cx, &settings(), &service, command),
        McpCommand::Disconnect(command) => setup::disconnect(cx, &settings(), command),
        McpCommand::Test(command) => check::test(
            cx,
            &settings(),
            |until| check::service(selection, until),
            command,
        ),
        McpCommand::Access {
            command: AccessCommand::List { output },
        } => {
            let outcome = connect_service(selection).and_then(|native| access(&native));
            finish(cx, "mcp access list", output, outcome)
        }
    }
}

/// Clients, endpoint and defaults. A service that is down leaves out only
/// what it alone knows.
fn status(control: &Path, projects: Vec<PathBuf>) -> Outcome {
    let clients = manage::list(&manage::Inputs {
        control,
        version: VERSION,
        projects,
        user: true,
    })?;
    let endpoint = crate::agents::endpoint(control, VERSION).ok();
    let defaults = crate::agents::workspace_defaults(control, VERSION).ok();
    let mut text = format!(
        "Endpoint: {}\n",
        endpoint
            .as_ref()
            .and_then(|endpoint| endpoint["url"].as_str())
            .unwrap_or("not available; the AIRK service is not running")
    );
    let entries = clients["entries"].as_array().into_iter().flatten();
    let mut any = false;
    for entry in entries.filter(|entry| !entry["status"].is_null()) {
        any = true;
        text.push_str(&format!(
            "{}: {} ({})\n",
            entry["agent"].as_str().unwrap_or_default(),
            entry["file"].as_str().unwrap_or_default(),
            entry["status"]
                .as_str()
                .unwrap_or_default()
                .replace('_', " ")
        ));
    }
    if !any {
        text.push_str("No client is connected.\n");
    }
    for entry in defaults
        .as_ref()
        .and_then(|defaults| defaults["entries"].as_array())
        .into_iter()
        .flatten()
    {
        text.push_str(&format!(
            "Default scope: {}\n",
            entry["folder"].as_str().unwrap_or_default()
        ));
    }
    Answer::new(
        json!({"clients": clients, "endpoint": endpoint, "defaults": defaults}),
        text,
    )
}

fn access(native: &dyn Native) -> Outcome {
    let library = Catalog::read(native)?;
    let availability = Pages::at(native, library.revision).availability()?;
    let (mut rows, mut text) = (Vec::new(), String::new());
    for index in library.folders() {
        let access = availability.get(&index.id);
        text.push_str(&format!("{}: {}\n", index.name, access_text(access)));
        rows.push(json!({
            "index_id": index.id, "name": index.name, "availability": value(&access)?,
        }));
    }
    if text.is_empty() {
        text = "No folders.".into();
    }
    Answer::new(
        json!({"catalog_revision": library.revision, "folders": rows}),
        text,
    )
}

#[cfg(test)]
mod tests;

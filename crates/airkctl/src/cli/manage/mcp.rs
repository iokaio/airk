// SPDX-License-Identifier: Apache-2.0
//! `airk mcp` and `airk skills`: what other programs may read, and how they
//! are connected.
use super::{
    super::{Context, Selection, VERSION, project_folders},
    Answer, Catalog, JsonOutput, Native, Outcome, Pages, Scope, connect as connect_service, finish,
    folder::access_text,
    refused,
    service::installed_control,
    value,
};
use crate::{
    agents::{Client, config, manage, skills},
    contract::{
        ErrorLine,
        reads::read_base,
        reply::{CliFailure, NativeData},
    },
};
use clap::Subcommand;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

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
    Config {
        #[arg(value_enum)]
        client: Client,
        /// The folder or group the client reads: NAME, folder:NAME, group:NAME or a stable ID.
        #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
        base: Option<String>,
        /// Use this project's settings file instead of your user settings.
        #[arg(long, value_name = "PATH")]
        project_folder: Option<PathBuf>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Add or update AIRK's entry in a client's settings.
    Connect {
        #[arg(value_enum)]
        client: Client,
        /// The folder or group the client reads: NAME, folder:NAME, group:NAME or a stable ID.
        #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
        base: String,
        /// Use this project's settings file instead of your user settings.
        #[arg(long, value_name = "PATH")]
        project_folder: Option<PathBuf>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Remove AIRK's entries from a client's settings.
    Disconnect {
        #[arg(value_enum)]
        client: Client,
        /// Use this project's settings file instead of your user settings.
        #[arg(long, value_name = "PATH")]
        project_folder: Option<PathBuf>,
        #[command(flatten)]
        output: JsonOutput,
    },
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

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum SkillsCommand {
    /// List the AIRK skills and where each is installed. Installs nothing.
    List {
        #[command(flatten)]
        output: JsonOutput,
    },
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: McpCommand) -> u8 {
    match command {
        McpCommand::Status { projects, output } => {
            let outcome = installed_control(selection)
                .and_then(|control| status(&control, project_folders(&projects)?));
            finish(cx, "mcp status", output, outcome)
        }
        McpCommand::Config {
            client,
            base,
            project_folder,
            output,
        } => {
            let outcome = configured(selection, base.as_deref()).and_then(|scope| {
                edit(selection, project_folder.as_deref(), |inputs, file| {
                    manage::manual(inputs, client, file, SERVER_KEY, scope.as_deref())
                })
            });
            finish(cx, "mcp config", output, outcome)
        }
        McpCommand::Connect {
            client,
            base,
            project_folder,
            output,
        } => {
            let outcome = configured(selection, Some(&base)).and_then(|scope| {
                edit(selection, project_folder.as_deref(), |inputs, file| {
                    manage::connect(inputs, client, file, SERVER_KEY, scope.as_deref())
                })
            });
            finish(cx, "mcp connect", output, outcome)
        }
        McpCommand::Disconnect {
            client,
            project_folder,
            output,
        } => {
            let outcome = edit(selection, project_folder.as_deref(), |inputs, file| {
                disconnect(inputs, client, file)
            });
            finish(cx, "mcp disconnect", output, outcome)
        }
        McpCommand::Access {
            command: AccessCommand::List { output },
        } => {
            let outcome = connect_service(selection).and_then(|native| access(&native));
            finish(cx, "mcp access list", output, outcome)
        }
    }
}

pub(in crate::cli) fn run_skills(
    cx: &mut Context,
    selection: &Selection,
    command: SkillsCommand,
) -> u8 {
    let SkillsCommand::List { output } = command;
    let outcome = installed_control(selection).and_then(|control| {
        let skills = skills::list(&control, crate::workbench::skill_executable)
            .map_err(|error| skills::error_line(skills::failure(error)))?;
        let text = skills_text(&skills);
        Answer::new(json!({"skills": skills}), text)
    });
    finish(cx, "skills list", output, outcome)
}

fn skills_text(agents: &Value) -> String {
    let mut text = String::new();
    for agent in agents.as_array().into_iter().flatten() {
        let name = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        text.push_str(&format!("{}\n", name(&agent["agent"])));
        for skill in agent["skills"].as_array().into_iter().flatten() {
            text.push_str(&format!(
                "  {}  {}\n",
                name(&skill["skill"]),
                name(&skill["status"]).replace('_', " ")
            ));
        }
    }
    text
}

/// The key of AIRK's entry in a client's settings.
const SERVER_KEY: &str = "airk";

/// The stable ID of `--in`, so a later rename does not disconnect the client.
fn configured(selection: &Selection, base: Option<&str>) -> Result<Option<String>, CliFailure> {
    let Some(base) = base.map(read_base).transpose()? else {
        return Ok(None);
    };
    Ok(Some(
        match Catalog::read(&connect_service(selection)?)?.scope(&base)? {
            Scope::Folder(folder) => folder.id.to_string(),
            Scope::Group(group) => group.id.to_string(),
        },
    ))
}

/// Run one client-settings operation on the user file, or on the file of the
/// named project.
fn edit(
    selection: &Selection,
    project: Option<&Path>,
    run: impl FnOnce(&manage::Inputs<'_>, config::Scope) -> Result<Value, ErrorLine>,
) -> Outcome {
    let control = installed_control(selection)?;
    let folders: Vec<PathBuf> = project.map(Path::to_owned).into_iter().collect();
    let inputs = manage::Inputs {
        control: &control,
        version: VERSION,
        projects: project_folders(&folders)?,
        user: project.is_none(),
    };
    let scope = if project.is_some() {
        config::Scope::Project
    } else {
        config::Scope::User
    };
    edited(run(&inputs, scope)?)
}

/// The native report. An action that failed fails the command.
fn edited(report: Value) -> Outcome {
    let text = report_text(&report);
    let failed = report["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|action| action["error"].as_str());
    if let Some(error) = failed {
        return Err(
            refused("agent_config_edit_refused", error).with_data(NativeData::document(report)?)
        );
    }
    Answer::new(report, text)
}

/// What changed in which file, and where the earlier settings were kept.
fn report_text(report: &Value) -> String {
    let mut text = String::new();
    let rows = report["actions"].as_array().into_iter().flatten();
    for row in rows.chain([report]) {
        if let Some(file) = row["file"].as_str() {
            text.push_str(match row["changed"].as_bool() {
                Some(true) => "Changed ",
                Some(false) => "Already set: ",
                None => "",
            });
            text.push_str(&format!("{file}\n"));
        }
        for member in ["entry", "text", "snippet"] {
            if let Some(entry) = row[member].as_str() {
                text.push_str(&format!("{entry}\n"));
            }
        }
        if let Some(message) = row.pointer("/recovery/message").and_then(Value::as_str) {
            text.push_str(&format!("{message}\n"));
        }
    }
    if text.is_empty() {
        text = "Nothing to change.".into();
    }
    text
}

/// Remove exactly the entries this client has in the chosen file.
fn disconnect(
    inputs: &manage::Inputs<'_>,
    client: Client,
    scope: config::Scope,
) -> Result<Value, ErrorLine> {
    let agent = manage::agent(client);
    let report = manage::report(inputs);
    let entries: Vec<_> = report
        .entries
        .iter()
        .filter(|entry| entry.agent == agent && entry.scope == scope && entry.status.is_some())
        .cloned()
        .collect();
    // With no selected entry, the shared removal would take every client's.
    if entries.is_empty() {
        return Ok(json!({"schema": 1, "actions": [], "blockers": report.blockers}));
    }
    manage::remove(inputs, None, &entries)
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

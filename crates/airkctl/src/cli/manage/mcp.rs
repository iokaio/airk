// SPDX-License-Identifier: Apache-2.0
//! `airk mcp`: what other programs may read, and how they are connected.
use super::{
    super::{Context, Selection, VERSION, project_folders},
    Answer, Catalog, JsonOutput, Native, Outcome, Pages, connect as connect_service, finish,
    folder::access_text,
    observe, reads, refusal, refused,
    service::installed_control,
    value,
};
use crate::{
    agents::manage,
    contract::{
        reads::read_base,
        reply::{CliFailure, NativeData},
    },
};
use airk_core::{
    agent_clients::admin::AgentSetupStatus,
    agent_tools,
    service::{ControlMethod, ControlResponse, MAX_TOOLS_CALL_REQUEST_BYTES},
};
use airk_ipc::agent_clients::setup::ClientSettings;
use check::TestCommand;
use clap::Subcommand;
use serde_json::{Map, Value, json};
use setup::{ConfigCommand, ConnectCommand, DisconnectCommand};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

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
        /// Use the Agent setup JSON view of personal settings and default locations.
        #[arg(long, requires = "json", conflicts_with = "projects")]
        setup: bool,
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
    /// List the tools that an agent gets. Needs no service.
    Tools {
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Print the full definition of one tool. Needs no service.
    Describe {
        tool: String,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Call one tool and get the reply that an agent gets.
    Call {
        tool: String,
        /// The folder or group to read (default: the saved default of the current folder).
        #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
        base: Option<String>,
        /// The tool's arguments, one JSON object. `-` reads standard input.
        #[arg(long, value_name = "FILE")]
        input: PathBuf,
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

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: McpCommand) -> u8 {
    let settings = ClientSettings::of_process;
    let service = || connect_service(selection).map(|native| Box::new(native) as Box<dyn Native>);
    let observed = || observe(selection).map(|native| Box::new(native) as Box<dyn Native>);
    match command {
        McpCommand::Status {
            projects,
            setup,
            output,
        } => {
            let outcome = if setup {
                observe(selection).and_then(|native| setup_status(&native, &settings()))
            } else {
                installed_control(selection)
                    .and_then(|control| status(&control, project_folders(&projects)?))
            };
            finish(cx, "mcp status", output, outcome)
        }
        McpCommand::Config(command) => {
            let service = if command.setup {
                &observed as setup::Service<'_>
            } else {
                &service
            };
            setup::config(cx, &settings(), service, command)
        }
        McpCommand::Connect(command) => {
            let service = if command.setup {
                &observed as setup::Service<'_>
            } else {
                &service
            };
            setup::connect(cx, &settings(), service, command)
        }
        McpCommand::Disconnect(command) => setup::disconnect(cx, &settings(), &observed, command),
        McpCommand::Test(command) => check::test(
            cx,
            &settings(),
            |until| check::service(selection, until),
            command,
        ),
        McpCommand::Tools { output } => finish(cx, "mcp tools", output, tools()),
        McpCommand::Describe { tool, output } => {
            finish(cx, "mcp describe", output, describe(&tool))
        }
        McpCommand::Call {
            tool,
            base,
            input,
            output,
        } => {
            let outcome = called(cx, selection, tool, base, &input);
            finish(cx, "mcp call", output, outcome)
        }
        McpCommand::Access {
            command: AccessCommand::List { output },
        } => {
            let outcome = connect_service(selection).and_then(|native| access(&native));
            finish(cx, "mcp access list", output, outcome)
        }
    }
}

/// The catalog of this build, one line for each tool as text.
fn tools() -> Outcome {
    let catalog = agent_tools::catalog();
    let text = catalog.iter().fold(String::new(), |text, tool| {
        let said = |member: &str| tool[member].as_str().unwrap_or_default();
        format!("{text}{}: {}\n", said("name"), said("description"))
    });
    Answer::new(json!({"tools": catalog}), text)
}

fn describe(tool: &str) -> Outcome {
    printed(
        agent_tools::definition(tool)
            .map_err(|error| refused(&error.code, &error.message))?
            .clone(),
    )
}

/// A document whose text is the same JSON, indented.
fn printed(document: Value) -> Outcome {
    let text = format!("{document:#}");
    Answer::new(document, text)
}

/// Ask the service, which answers as it answers an agent. Only without `--in`
/// does the current folder choose the saved default.
fn called(
    cx: &mut Context,
    selection: &Selection,
    tool: String,
    scope: Option<String>,
    input: &Path,
) -> Outcome {
    scope.as_deref().map(read_base).transpose()?;
    let arguments = arguments(cx, input)?;
    let workspace = match &scope {
        Some(_) => None,
        None => std::env::current_dir()
            .ok()
            .and_then(|path| path.to_str().map(str::to_owned)),
    };
    let read_attempt = reads::attempt(cx, &tool)?;
    answered(&connect_service(selection)?.ask(ControlMethod::AgentTool {
        name: tool,
        arguments,
        scope,
        workspace,
        usage_client: airk_core::usage::ClientFamily::Cli,
        read_attempt,
    })?)
}

/// The one JSON object of `--input`.
fn arguments(cx: &mut Context, input: &Path) -> Result<Map<String, Value>, CliFailure> {
    let unreadable = |error: std::io::Error| {
        CliFailure::usage(
            "tool_input_unreadable",
            &format!("The file given with --input could not be read: {error}."),
        )
    };
    let mut file;
    let source: &mut dyn Read = if input == Path::new("-") {
        cx.io.stdin
    } else {
        file = std::fs::File::open(input).map_err(unreadable)?;
        &mut file
    };
    let mut bytes = Vec::new();
    source
        .take(MAX_TOOLS_CALL_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() > MAX_TOOLS_CALL_REQUEST_BYTES {
        return Err(CliFailure::usage(
            "tool_input_too_large",
            &format!("The input is larger than {MAX_TOOLS_CALL_REQUEST_BYTES} bytes."),
        ));
    }
    serde_json::from_slice(&bytes).map_err(|_| {
        CliFailure::usage(
            "tool_input_invalid",
            "The input is not one JSON object with the tool's arguments.",
        )
        .with_hint("airk mcp describe <tool>")
    })
}

/// The tool's own reply. A refusal keeps its code, and its details are `data`.
fn answered(response: &ControlResponse) -> Outcome {
    let ControlResponse::ToolResult { result } = response else {
        return Err(refusal(response));
    };
    let reply = &result["structuredContent"];
    if result["isError"] == false {
        return printed(reply.clone());
    }
    let error = &reply["error"];
    // Help explains a refusal beside its code.
    let message = error["message"].as_str().or(reply["guidance"].as_str());
    let mut failure = refused(
        error["code"].as_str().unwrap_or_default(),
        message.unwrap_or_default(),
    );
    failure.error.retryable = error["retryable"] == true;
    failure.error.retry_after_ms = error["retry_after_ms"].as_u64();
    if let details @ Value::Object(_) = &error["details"] {
        failure = failure.with_data(NativeData::document(json!({"details": details}))?);
    }
    Err(failure)
}

/// Clients, endpoint and defaults. A service that is down leaves out only
/// what it alone knows.
fn setup_status(native: &dyn Native, settings: &ClientSettings) -> Outcome {
    let endpoint = setup::endpoint(native)?;
    let choices = Catalog::read(native)?.agent_places(native)?;
    let clients = settings.status(&endpoint);
    Answer::new(
        value(&AgentSetupStatus::new(endpoint, clients, choices))?,
        "",
    )
}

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

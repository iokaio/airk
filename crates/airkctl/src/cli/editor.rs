// SPDX-License-Identifier: Apache-2.0
//! `airk editor`: the editor extension's use of shared access. The family is
//! hidden, and T16 replaces it with the public `mcp` and `skills` commands.
use super::{
    Context, Selection, VERSION,
    manage::{Answer, JsonOutput, Outcome, finish, service::installed_control},
    project_folders,
};
use crate::{
    agents::{Client, config, manage, skills},
    contract::{ErrorLine, reply::CliFailure},
};
use airk_core::identity::Incarnation;
use clap::Subcommand;
use serde_json::Value;
use std::path::PathBuf;

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(super) enum EditorCommand {
    /// Agent client files and personal skills.
    Agents {
        #[command(subcommand)]
        command: AgentsCommand,
    },
}

impl EditorCommand {
    /// Personal skills need a process that the editor started itself. A
    /// session cannot relay them.
    pub(super) fn needs_owner(&self) -> bool {
        let Self::Agents { command } = self;
        matches!(command, AgentsCommand::Skills { .. })
    }
}

/// The service a command asks, when it is not the installed one.
#[derive(clap::Args)]
pub(super) struct Service {
    #[arg(long)]
    runtime_dir: Option<PathBuf>,
}

/// The client file a command reads or writes.
#[derive(clap::Args)]
pub(super) struct Target {
    #[arg(long, value_enum)]
    client: Client,
    /// Use this user's configuration file instead of the project file.
    #[arg(long)]
    user: bool,
    /// The project folder (default: the current directory).
    #[arg(long = "project-folder", value_name = "PROJECT")]
    project: Option<PathBuf>,
    #[arg(long, default_value = "airk")]
    server_key: String,
}

/// The client files a command inspects.
#[derive(clap::Args)]
pub(super) struct Files {
    /// A project folder to check (repeatable; default: the current directory).
    #[arg(long = "project-folder")]
    projects: Vec<PathBuf>,
    /// Leave this user's agent configuration files out.
    #[arg(long)]
    no_user: bool,
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(super) enum AgentsCommand {
    /// Inspect, install, update, remove or restore personal agent skills.
    Skills {
        #[command(flatten)]
        command: skills::Command,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Read the local endpoint agents use.
    Endpoint {
        #[command(flatten)]
        service: Service,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Print exact manual setup text for one client and file.
    Manual {
        #[command(flatten)]
        service: Service,
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Classify AIRK's entries in agent configuration files.
    List {
        #[command(flatten)]
        service: Service,
        #[command(flatten)]
        files: Files,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Write the AIRK entry of one client.
    Connect {
        #[command(flatten)]
        service: Service,
        #[command(flatten)]
        target: Target,
        /// The group or folder this agent reads, by ID or name.
        #[arg(long = "scope")]
        configured_scope: Option<String>,
        /// Not used. No entry names a client executable.
        #[arg(long = "client-executable")]
        _airkctl: Option<PathBuf>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Rewrite AIRK entries that name another endpoint or carry old credential fields.
    Repair {
        #[command(flatten)]
        service: Service,
        #[command(flatten)]
        files: Files,
        #[arg(long)]
        connection_id: Option<Incarnation>,
        #[arg(long = "client-executable")]
        _airkctl: Option<PathBuf>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Remove AIRK entries, optionally selecting exact list rows or a connection.
    Remove {
        #[command(flatten)]
        service: Service,
        #[command(flatten)]
        files: Files,
        #[arg(long)]
        connection_id: Option<Incarnation>,
        /// Remove exactly this complete Entry JSON from the list (repeatable).
        #[arg(long = "entry", value_parser = parse_agent_entry, conflicts_with = "connection_id")]
        entries: Vec<config::Entry>,
        #[command(flatten)]
        output: JsonOutput,
    },
}

fn parse_agent_entry(value: &str) -> Result<config::Entry, String> {
    if value.len() > crate::contract::MAX_INVOKE_ARG_BYTES {
        return Err("agent entry exceeds the 32 KiB argument limit".into());
    }
    serde_json::from_str(value).map_err(|error| format!("invalid agent Entry: {error}"))
}

pub(super) fn run(cx: &mut Context, selection: &Selection, command: EditorCommand) -> u8 {
    let EditorCommand::Agents { command } = command;
    let (name, output, outcome) = match command {
        AgentsCommand::Skills { command, output } => (
            "editor agents skills",
            output,
            control(selection, None).and_then(|control| {
                report(
                    command
                        .run(&control, crate::workbench::skill_executable)
                        .map_err(|error| skills::error_line(skills::failure(error))),
                )
            }),
        ),
        AgentsCommand::Endpoint { service, output } => (
            "editor agents endpoint",
            output,
            control(selection, Some(service))
                .and_then(|control| report(crate::agents::endpoint(&control, VERSION))),
        ),
        AgentsCommand::Manual {
            service,
            target,
            output,
        } => (
            "editor agents manual",
            output,
            on_target(selection, service, &target, |inputs, scope| {
                manage::manual(inputs, target.client, scope, &target.server_key, None)
            }),
        ),
        AgentsCommand::Connect {
            service,
            target,
            configured_scope,
            output,
            ..
        } => (
            "editor agents connect",
            output,
            on_target(selection, service, &target, |inputs, scope| {
                manage::connect(
                    inputs,
                    target.client,
                    scope,
                    &target.server_key,
                    configured_scope.as_deref(),
                )
            }),
        ),
        AgentsCommand::List {
            service,
            files,
            output,
        } => (
            "editor agents list",
            output,
            on_files(selection, service, &files, manage::list),
        ),
        AgentsCommand::Repair {
            service,
            files,
            connection_id,
            output,
            ..
        } => (
            "editor agents repair",
            output,
            on_files(selection, service, &files, |inputs| {
                manage::repair(inputs, connection_id)
            }),
        ),
        AgentsCommand::Remove {
            service,
            files,
            connection_id,
            entries,
            output,
        } => (
            "editor agents remove",
            output,
            on_files(selection, service, &files, |inputs| {
                manage::remove(inputs, connection_id, &entries)
            }),
        ),
    };
    finish(cx, name, output, outcome)
}

fn control(selection: &Selection, service: Option<Service>) -> Result<PathBuf, CliFailure> {
    match service.and_then(|service| service.runtime_dir) {
        Some(control) => Ok(control),
        None => installed_control(selection),
    }
}

/// The unchanged native report; its text is the same document, indented.
fn report(result: Result<Value, ErrorLine>) -> Outcome {
    let document = result?;
    let text = serde_json::to_string_pretty(&document)
        .map_err(|error| super::manage::internal(&error.to_string()))?;
    Answer::new(document, text)
}

fn on_target(
    selection: &Selection,
    service: Service,
    target: &Target,
    run: impl FnOnce(&manage::Inputs<'_>, config::Scope) -> Result<Value, ErrorLine>,
) -> Outcome {
    let control = control(selection, Some(service))?;
    let inputs = manage::Inputs {
        control: &control,
        version: VERSION,
        projects: project_folders(target.project.as_slice())?,
        user: target.user,
    };
    let scope = if target.user {
        config::Scope::User
    } else {
        config::Scope::Project
    };
    report(run(&inputs, scope))
}

fn on_files(
    selection: &Selection,
    service: Service,
    files: &Files,
    run: impl FnOnce(&manage::Inputs<'_>) -> Result<Value, ErrorLine>,
) -> Outcome {
    let control = control(selection, Some(service))?;
    report(run(&manage::Inputs {
        control: &control,
        version: VERSION,
        projects: project_folders(&files.projects)?,
        user: !files.no_user,
    }))
}

#[cfg(test)]
mod tests;

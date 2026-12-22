// SPDX-License-Identifier: Apache-2.0
//! `airk mcp config`, `connect` and `disconnect`: AIRK's own entry in the
//! settings of a client. `airk_ipc::agent_clients::setup` makes every change;
//! this module finds the service and the default search location, asks, and
//! shows what it answers. No option accepts a settings file.
use super::super::{
    super::{Context, project_folders},
    Answer, Catalog, JsonOutput, Native, Outcome, Pages, Scope, can_ask, refusal, refused,
    review::{Terminal, review_required},
    shown_path,
    skills::{client_name, now_unix_ms, write},
    value,
};
use crate::contract::{
    ExitClass,
    literal::{quoted, visible},
    reads::{ReadBase, read_base},
    reply::{CliError, CliFailure},
};
use airk_core::{
    agent_clients::setup::{
        Client, ClientAction, ClientChange, ClientReview, DefaultLocation, EntryChange,
        FileChosenBy, LocationKind, NOT_OBSERVED, SetupRefusal, SetupWarning,
    },
    service::{ControlMethod, ControlResponse},
};
use airk_ipc::agent_clients::setup::{ClientSettings, Connection, Request};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub(in crate::cli) struct ConfigCommand {
    #[arg(value_parser = client_name())]
    client: Client,
    /// Where the client starts to search: NAME, folder:NAME, group:NAME or a stable ID. This gives no access.
    #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
    base: Option<String>,
    /// Use this project's settings file instead of your user settings.
    #[arg(long, value_name = "PATH")]
    project_folder: Option<PathBuf>,
    /// Use the Agent setup JSON view of personal settings.
    #[arg(long, requires = "json", conflicts_with = "project_folder")]
    pub(super) setup: bool,
    #[command(flatten)]
    output: JsonOutput,
}

#[derive(clap::Args)]
pub(in crate::cli) struct ConnectCommand {
    #[arg(value_parser = client_name())]
    client: Client,
    /// Where the client starts to search: NAME, folder:NAME, group:NAME or a stable ID. This gives no access.
    #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
    base: String,
    /// Use this project's settings file instead of your user settings.
    #[arg(long, value_name = "PATH")]
    project_folder: Option<PathBuf>,
    /// Use the Agent setup JSON view of personal settings.
    #[arg(long, requires = "json", conflicts_with = "project_folder")]
    pub(super) setup: bool,
    #[command(flatten)]
    approval: Approval,
    #[command(flatten)]
    output: JsonOutput,
}

#[derive(clap::Args)]
pub(in crate::cli) struct DisconnectCommand {
    #[arg(value_parser = client_name())]
    client: Client,
    /// Use this project's settings file instead of your user settings.
    #[arg(long, value_name = "PATH")]
    project_folder: Option<PathBuf>,
    /// Use the Agent setup JSON view of personal settings.
    #[arg(long, requires = "json", conflicts_with = "project_folder")]
    pub(super) setup: bool,
    #[command(flatten)]
    approval: Approval,
    #[command(flatten)]
    output: JsonOutput,
}

#[derive(clap::Args)]
struct Approval {
    /// Print the change and its request ID. Changes nothing.
    #[arg(long, conflicts_with = "apply")]
    preview: bool,
    /// Make the change with this request ID, if it is still the same.
    #[arg(long, value_name = "REQUEST-ID")]
    apply: Option<String>,
}

/// Where the commands get the service from. `connect` starts it; a disconnect
/// never asks.
pub(super) type Service<'a> = &'a dyn Fn() -> Result<Box<dyn Native>, CliFailure>;

pub(super) fn config(
    cx: &mut Context,
    settings: &ClientSettings,
    service: Service<'_>,
    command: ConfigCommand,
) -> u8 {
    let run = || -> Outcome {
        let base = command.base.as_deref();
        let project = project(command.project_folder)?;
        let native = service()?;
        let location = base
            .map(|base| chosen_location(native.as_ref(), base, command.setup))
            .transpose()?;
        let shown = settings
            .config(
                command.client,
                project.as_deref(),
                &endpoint(native.as_ref())?,
                location.as_ref().map(|location| location.id.as_str()),
            )
            .map_err(failure)?;
        let mut text = format!(
            "Add this to {}{}\n\n{}\n",
            file_text(&shown.file),
            because(shown.chosen_by),
            shown.text
        );
        if let Some(command) = &shown.command {
            let _ = writeln!(
                text,
                "Or run {}'s own command. AIRK does not run it:\n\n  {command}\n",
                shown.client.label()
            );
        }
        text.push_str(NOT_OBSERVED);
        Answer::new(value(&shown)?, text)
    };
    let outcome = run();
    write(cx, "mcp config", command.output, outcome)
}

pub(super) fn connect(
    cx: &mut Context,
    settings: &ClientSettings,
    service: Service<'_>,
    command: ConnectCommand,
) -> u8 {
    let ConnectCommand {
        client,
        base,
        project_folder,
        setup,
        approval,
        output,
    } = command;
    let request = || -> Result<Request, CliFailure> {
        let native = service()?;
        Ok(Request {
            client,
            project: project(project_folder.clone())?,
            connect: Some(Connection {
                default: chosen_location(native.as_ref(), &base, setup)?,
                url: endpoint(native.as_ref())?,
            }),
        })
    };
    let outcome = change(
        cx,
        settings,
        approval,
        output,
        project_folder.as_deref(),
        &|wanted| setup_endpoint(setup, wanted, service),
        request,
    );
    write(cx, "mcp connect", output, outcome)
}

pub(super) fn disconnect(
    cx: &mut Context,
    settings: &ClientSettings,
    service: Service<'_>,
    command: DisconnectCommand,
) -> u8 {
    let DisconnectCommand {
        client,
        project_folder,
        setup,
        approval,
        output,
    } = command;
    let request = || -> Result<Request, CliFailure> {
        Ok(Request {
            client,
            project: project(project_folder.clone())?,
            connect: None,
        })
    };
    let outcome = change(
        cx,
        settings,
        approval,
        output,
        project_folder.as_deref(),
        &|wanted| setup_endpoint(setup, wanted, service),
        request,
    );
    write(cx, "mcp disconnect", output, outcome)
}

/// Preview, or make the change that the user approved. Whether that is
/// possible at all is decided before the service starts. While the user reads
/// the review, the address, the default search location or what agents may read
/// can change. So `request` runs again after the answer, and the result must
/// still be the reviewed one.
fn change(
    cx: &mut Context,
    settings: &ClientSettings,
    approval: Approval,
    output: JsonOutput,
    given_project: Option<&Path>,
    endpoint: &dyn Fn(&Request) -> Result<Option<String>, CliFailure>,
    request: impl Fn() -> Result<Request, CliFailure>,
) -> Outcome {
    if approval.apply.is_none() && !approval.preview && !can_ask(cx, output) {
        return Err(review_required());
    }
    let mut wanted = request()?;
    let mut address = endpoint(&wanted)?;
    let request_id = if let Some(id) = approval.apply {
        id
    } else {
        let review = match &address {
            Some(address) => settings.preview_for_browser(&wanted, now_unix_ms(), address),
            None => settings.preview(&wanted, now_unix_ms()),
        }
        .map_err(|refusal| by_hand(refusal, &wanted))?;
        let mut text = review_text(&review.change, given_project);
        if approval.preview {
            text.push_str(&next(&review));
            return Answer::new(value(&review)?, text);
        }
        if review.change.change != EntryChange::None {
            Terminal {
                input: cx.io.stdin,
                output: cx.io.stdout,
            }
            .agrees(&text, None)?;
            wanted = request()?;
            address = endpoint(&wanted)?;
        }
        review.request_id
    };
    let result = match &address {
        Some(address) => {
            settings.apply_for_browser(&wanted, &request_id, now_unix_ms(), address, &|| true)
        }
        None => settings.apply(&wanted, &request_id, now_unix_ms()),
    }
    .map_err(|refusal| by_hand(refusal, &wanted))?;
    Answer::new(
        value(&result)?,
        result_text(&result.change, wanted.project.is_some()),
    )
}

fn setup_endpoint(
    setup: bool,
    wanted: &Request,
    service: Service<'_>,
) -> Result<Option<String>, CliFailure> {
    if !setup {
        return Ok(None);
    }
    match &wanted.connect {
        Some(connection) => Ok(Some(connection.url.clone())),
        None => endpoint(service()?.as_ref()).map(Some),
    }
}

fn chosen_location(
    native: &dyn Native,
    base: &str,
    setup: bool,
) -> Result<DefaultLocation, CliFailure> {
    if !setup {
        return location(native, &read_base(base)?);
    }
    Catalog::read(native)?
        .agent_places(native)?
        .into_iter()
        .find(|place| place.id == base)
        .ok_or_else(|| {
            refused(
                "default_unusable",
                "The default search location is unavailable.",
            )
        })
}

pub(super) fn project(folder: Option<PathBuf>) -> Result<Option<PathBuf>, CliFailure> {
    let Some(folder) = folder else {
        return Ok(None);
    };
    Ok(project_folders(&[folder])?.pop())
}

/// The folder or group of `--in`, by its stable ID, and how much of it agents
/// may read now.
fn location(native: &dyn Native, base: &ReadBase) -> Result<DefaultLocation, CliFailure> {
    let library = Catalog::read(native)?;
    let availability = Pages::at(native, library.revision).availability()?;
    let readable = |id| {
        availability
            .get(id)
            .is_some_and(|access| access.enabled && access.review.is_none())
    };
    let count = |folders: usize| u32::try_from(folders).unwrap_or(u32::MAX);
    Ok(match library.scope(base)? {
        Scope::Folder(folder) => DefaultLocation {
            kind: LocationKind::Folder,
            id: folder.id.to_string(),
            name: folder.name.clone(),
            folders: 1,
            available: u32::from(readable(&folder.id)),
        },
        Scope::Group(group) => {
            let folders: Vec<_> = library.members(group.id).collect();
            DefaultLocation {
                kind: LocationKind::Group,
                id: group.id.to_string(),
                name: group.name.clone(),
                folders: count(folders.len()),
                available: count(
                    folders
                        .iter()
                        .filter(|member| readable(&member.index_id))
                        .count(),
                ),
            }
        }
    })
}

/// The address that the running service answers at.
pub(super) fn endpoint(native: &dyn Native) -> Result<String, CliFailure> {
    match native.ask(ControlMethod::AgentEndpoint {})? {
        ControlResponse::AgentEndpoint { endpoint, .. } => Ok(endpoint.url.to_string()),
        ControlResponse::AgentRefused { message } => {
            Err(refused("endpoint_unavailable", &message).with_hint("airk service status"))
        }
        other => Err(refusal(&other)),
    }
}

pub(super) fn failure(refusal: SetupRefusal) -> CliFailure {
    let class = if refusal.is_unknown() {
        ExitClass::OutcomeUnknown
    } else if refusal.is_usage() {
        ExitClass::Usage
    } else {
        ExitClass::Refused
    };
    CliFailure::new(
        class,
        CliError::new(&refusal.code, refusal.retryable, &refusal.message),
    )
}

/// As [`failure`], with the command that prints the text to paste, when AIRK
/// cannot edit the file itself.
fn by_hand(refusal: SetupRefusal, request: &Request) -> CliFailure {
    let Some(connection) = request.connect.as_ref().filter(|_| refusal.by_hand()) else {
        return failure(refusal);
    };
    let mut hint = format!(
        "airk mcp config {} --in {}",
        request.client.id(),
        connection.default.id
    );
    if let Some(project) = &request.project {
        let _ = write!(hint, " --project-folder {}", argument(project));
    }
    failure(refusal).with_hint(&hint)
}

/// A path as one argument of a command, or `PATH` when a shell would read
/// something else in it.
fn argument(path: &Path) -> String {
    let path = shown_path(&path.display().to_string());
    if visible(&path) != path || path.contains(['"', '$', '`', '%', '!']) {
        "PATH".into()
    } else {
        format!("\"{path}\"")
    }
}

/// The path of a settings file, on one line.
fn file_text(path: &str) -> String {
    visible(&shown_path(path))
}

fn because(chosen_by: FileChosenBy) -> String {
    chosen_by
        .variable()
        .map(|variable| format!("  (from {variable})"))
        .unwrap_or_default()
}

fn row(text: &mut String, heading: &str, value: &str) {
    let _ = writeln!(text, "{heading:<15}{value}");
}

/// The place and the entry before and after, as the settings file has them.
fn review_text(change: &ClientChange, given: Option<&Path>) -> String {
    let mut text = String::new();
    row(&mut text, "Client", change.client.label());
    if let Some(project) = &change.project_folder {
        let shown = file_text(project);
        let from = given.filter(|given| {
            std::path::absolute(given)
                .map(crate::cli::plain)
                .map_or(true, |path| path != Path::new(project))
        });
        let location = match from {
            Some(given) => format!(
                "{shown} (resolved from {})",
                file_text(&given.display().to_string())
            ),
            None => shown,
        };
        row(&mut text, "Project folder", &location);
    }
    let new = if change.file_exists {
        ""
    } else {
        "  (does not exist)"
    };
    let file = file_text(&change.file);
    row(
        &mut text,
        "Settings file",
        &format!("{file}{new}{}", because(change.chosen_by)),
    );
    if let Some(url) = &change.url {
        row(&mut text, "Address", url);
    }
    if let Some(location) = &change.default {
        row(&mut text, "Starts in", &location_text(location));
    }
    if change.change != EntryChange::None {
        for (heading, entry) in [("Now", &change.before), ("After", &change.after)] {
            match entry {
                Some(entry) => {
                    let _ = writeln!(text, "\n{heading}:");
                    for line in entry.lines() {
                        let _ = writeln!(text, "  {}", visible(line));
                    }
                }
                None => {
                    let _ = writeln!(text, "\n{heading}: no AIRK entry");
                }
            }
        }
        text.push('\n');
    }
    notes(&mut text, change);
    text.push_str(match change.change {
        EntryChange::Add => "Add AIRK's entry. Nothing else in the file changes.\n",
        EntryChange::Update => "Change AIRK's entry. Nothing else in the file changes.\n",
        EntryChange::Remove => "Remove AIRK's entry. Nothing else in the file changes.\n",
        EntryChange::None if change.action == ClientAction::Disconnect => {
            "Nothing to change. This file has no AIRK entry.\n"
        }
        EntryChange::None => "Nothing to change. The entry is already set.\n",
    });
    text
}

fn location_text(location: &DefaultLocation) -> String {
    let name = quoted(&location.name);
    let kind = match location.kind {
        LocationKind::Folder => "folder",
        LocationKind::Group => "group",
    };
    let covers = match (location.kind, location.available, location.folders) {
        (LocationKind::Folder, _, _) => String::new(),
        (LocationKind::Group, available, folders) => {
            format!("  (agents may read {available} of its {folders} folders)")
        }
    };
    format!("{kind} {name}{covers}")
}

fn notes(text: &mut String, change: &ClientChange) {
    for warning in &change.warnings {
        let _ = writeln!(
            text,
            "Warning: {}",
            match warning {
                SetupWarning::DefaultPartial =>
                    "agents may not read every folder of this default search location. They get results from the others only.",
                SetupWarning::EntryDisabled =>
                    "this entry is turned off in the client. Turn it on there.",
            }
        );
    }
    for other in &change.other_entries {
        let _ = writeln!(
            text,
            "Also there: AIRK's entry {} in {}. This change leaves it alone.",
            quoted(&other.server_key),
            file_text(&other.file)
        );
    }
}

/// How a script makes this change.
fn next(review: &ClientReview) -> String {
    if review.change.change == EntryChange::None {
        return String::new();
    }
    format!(
        "Request ID: {id}\nTo make this change, run the same command with --apply {id} instead of --preview.\n",
        id = review.request_id
    )
}

fn result_text(change: &ClientChange, project: bool) -> String {
    let mut text = String::new();
    let (client, file) = (change.client.label(), file_text(&change.file));
    let _ = match change.change {
        EntryChange::Add | EntryChange::Update => {
            writeln!(text, "{client} has AIRK's entry in {file}.")
        }
        EntryChange::Remove => writeln!(text, "Removed AIRK's entry from {file}."),
        EntryChange::None if change.action == ClientAction::Disconnect => {
            writeln!(text, "Nothing to change. {file} has no AIRK entry.")
        }
        EntryChange::None => writeln!(text, "Nothing to change. {file} has this entry."),
    };
    if change.change == EntryChange::None {
        notes(&mut text, change);
    }
    if change.action == ClientAction::Connect {
        let place = if project {
            " --project-folder PATH"
        } else {
            ""
        };
        let _ = writeln!(
            text,
            "{NOT_OBSERVED}\nTest the connection: airk mcp test {}{place}",
            change.client.id()
        );
    }
    text
}

#[cfg(test)]
mod tests;

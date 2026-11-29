// SPDX-License-Identifier: Apache-2.0
//! `agents list`, `connect`, `repair` and `remove` (split steps 3e.6–3e.8):
//! the command layer over `config`. The service supplies the M15a endpoint
//! URL; `airkctl` reads and writes the files as the invoking user (§6.4). The
//! service never writes them. U110: no connection is enrolled or consulted.
use super::config::{self, Agent, Class, Observations, Platform, Scope, Target, UserEnv};
use crate::contract::{ErrorLine, ExitClass};
use airk_core::identity::Incarnation;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn refused(message: impl std::fmt::Display) -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "operation_failed",
        false,
        &message.to_string(),
    )
}

fn edit_failed(error: config::EditFailure) -> ErrorLine {
    let (class, code) = match error.kind {
        config::EditFailureKind::OutcomeUnknown => (
            ExitClass::OutcomeUnknown,
            "agent_config_edit_outcome_unknown",
        ),
        config::EditFailureKind::ConflictRetained => {
            (ExitClass::Refused, "agent_config_edit_conflict_retained")
        }
        config::EditFailureKind::Refused => (ExitClass::Refused, "agent_config_edit_refused"),
    };
    let reason = match error.kind {
        config::EditFailureKind::Refused => {
            airk_core::agent_manual::AgentConfigRefusalReason::AutomaticPolicy
        }
        config::EditFailureKind::ConflictRetained => {
            airk_core::agent_manual::AgentConfigRefusalReason::ConflictRetained
        }
        config::EditFailureKind::OutcomeUnknown => {
            airk_core::agent_manual::AgentConfigRefusalReason::OutcomeUnknown
        }
    };
    let mut line = ErrorLine::new(class, code, false, &error.to_string());
    line.native = serde_json::to_value(airk_core::agent_manual::AgentConfigRefusal {
        reason,
        detail: error.to_string(),
        file: String::new(),
        manual: None,
    })
    .ok();
    line
}

fn edit_failed_at(
    error: config::EditFailure,
    file: &Path,
    manual: Option<&airk_core::agent_manual::AgentManualEntry>,
) -> ErrorLine {
    let mut line = edit_failed(error);
    if let Some(native) = line.native.as_mut() {
        native["file"] = json!(file);
        native["manual"] = json!(manual);
    }
    line
}

fn manual_client(client: super::Client) -> airk_core::agent_manual::ManualClient {
    match client {
        super::Client::Claude => airk_core::agent_manual::ManualClient::Claude,
        super::Client::Codex => airk_core::agent_manual::ManualClient::Codex,
        super::Client::Vscode => airk_core::agent_manual::ManualClient::Vscode,
    }
}

fn manual_entry(
    client: super::Client,
    scope: Scope,
    file: &Path,
    server_key: &str,
    url: &str,
    configured_scope: Option<&str>,
) -> Result<airk_core::agent_manual::AgentManualEntry, ErrorLine> {
    let file = file
        .to_str()
        .ok_or_else(|| refused("manual configuration target is not UTF-8"))?
        .to_owned();
    airk_core::agent_manual::entry_scoped(
        manual_client(client),
        match scope {
            Scope::Project => airk_core::agent_manual::ManualScope::Project,
            Scope::User => airk_core::agent_manual::ManualScope::User,
        },
        file,
        server_key,
        url.parse().map_err(refused)?,
        configured_scope,
    )
    .map_err(refused)
}

/// Read-only canonical manual setup for the selected client and exact target.
pub fn manual(
    inputs: &Inputs<'_>,
    client: super::Client,
    scope: Scope,
    server_key: &str,
) -> Result<Value, ErrorLine> {
    let project = inputs
        .projects
        .first()
        .ok_or_else(|| refused("manual setup needs a project folder"))?;
    let file = target_file(agent(client), scope, project)?;
    let endpoint = crate::agents::endpoint(inputs.control, inputs.version)?;
    let url = endpoint["url"]
        .as_str()
        .ok_or_else(|| refused("the AIRK service's HTTP endpoint names no URL"))?;
    serde_json::to_value(manual_entry(client, scope, &file, server_key, url, None)?)
        .map_err(refused)
}

/// The client `connect` writes for.
pub fn agent(client: super::Client) -> Agent {
    match client {
        super::Client::Claude => Agent::Claude,
        super::Client::Codex => Agent::Codex,
        super::Client::Vscode => Agent::Copilot,
    }
}

/// Where the files are and which service to ask.
pub struct Inputs<'a> {
    pub control: &'a Path,
    pub version: &'a str,
    /// The installed `airkctl`: the command Claude Code's hooks run (decision A7).
    pub airkctl: &'a Path,
    /// Project folders to check (absolute).
    pub projects: Vec<PathBuf>,
    /// Include this user's agent configuration files.
    pub user: bool,
}

fn user_env() -> UserEnv {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    UserEnv {
        home: if cfg!(windows) {
            var("USERPROFILE").or_else(|| var("HOME"))
        } else {
            var("HOME")
        },
        appdata: var("APPDATA"),
        codex_home: var("CODEX_HOME"),
        claude_config_dir: var("CLAUDE_CONFIG_DIR"),
        xdg_config_home: var("XDG_CONFIG_HOME"),
        vscode_portable: var("VSCODE_PORTABLE"),
    }
}

/// The live endpoint URL, when the service answers.
fn endpoint_url(inputs: &Inputs<'_>) -> Option<String> {
    crate::agents::endpoint(inputs.control, inputs.version)
        .ok()
        .and_then(|endpoint| endpoint["url"].as_str().map(str::to_owned))
}

fn observe<T>(inputs: &Inputs<'_>, read: impl FnOnce(&Observations<'_>) -> T) -> T {
    let url = endpoint_url(inputs);
    let observations = Observations {
        endpoint_url: url.as_deref(),
        path_exists: &config::path_exists,
        verified_launchers: &[],
        windows: cfg!(windows),
    };
    read(&observations)
}

/// Classify every recognized entry in the selected files.
pub fn report(inputs: &Inputs<'_>) -> config::Report {
    observe(inputs, |observations| {
        let (user_files, mut blockers) = if inputs.user {
            config::expand_user_files(&config::user_locations(Platform::host(), &user_env()))
        } else {
            (Vec::new(), Vec::new())
        };
        let mut report = config::list(&inputs.projects, &user_files, observations);
        report.blockers.append(&mut blockers);
        report
    })
}

/// `agents list`.
pub fn list(inputs: &Inputs<'_>) -> Result<Value, ErrorLine> {
    serde_json::to_value(report(inputs)).map_err(refused)
}

/// The file `connect` writes for `agent` at `scope`.
fn target_file(agent: Agent, scope: Scope, project: &Path) -> Result<PathBuf, ErrorLine> {
    match scope {
        Scope::Project => config::PROJECT_FILES
            .iter()
            .find(|(known, _)| *known == agent)
            .map(|(_, parts)| {
                parts
                    .iter()
                    .fold(project.to_path_buf(), |path, part| path.join(part))
            })
            .ok_or_else(|| refused("no project configuration file for this client")),
        Scope::User => config::user_locations(Platform::host(), &user_env())
            .files
            .into_iter()
            .find(|(known, _)| *known == agent)
            .map(|(_, path)| PathBuf::from(path))
            .ok_or_else(|| refused("this user's configuration folder is unavailable")),
    }
}

/// `agents connect` (U110): write the entry naming the live endpoint URL
/// with the `X-AIRK-Response-Mode` header and, with `--scope`, the
/// `X-AIRK-Scope` header naming the index set or index the agent reads
/// (user decision, 27 November 2026). Nothing is enrolled.
pub fn connect(
    inputs: &Inputs<'_>,
    client: super::Client,
    scope: Scope,
    server_key: &str,
    configured_scope: Option<&str>,
) -> Result<Value, ErrorLine> {
    let agent = agent(client);
    let project = inputs
        .projects
        .first()
        .cloned()
        .ok_or_else(|| refused("connect needs a project folder"))?;
    let file = target_file(agent, scope, &project)?;
    let admission = config::preflight_edit(&file);
    let endpoint = crate::agents::endpoint(inputs.control, inputs.version);
    // A refused write remains refused even if the service is unavailable. Public
    // endpoint metadata supplies manual recovery; it grants no write authority.
    let manual = endpoint
        .as_ref()
        .ok()
        .and_then(|endpoint| endpoint["url"].as_str())
        .and_then(|url| manual_entry(client, scope, &file, server_key, url, configured_scope).ok());
    admission.map_err(|error| edit_failed_at(error, &file, manual.as_ref()))?;
    let endpoint = endpoint?;
    let url = endpoint["url"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| refused("the AIRK service's HTTPS endpoint names no URL"))?;
    let changed = config::edit_file_for(
        config::EditOperation::Connect,
        &file,
        (scope == Scope::Project).then_some(project.as_path()),
        true,
        |source| config::connect_scoped(agent, scope, source, server_key, &url, configured_scope),
    )
    .map_err(|error| edit_failed_at(error, &file, manual.as_ref()))?;
    // Connecting Claude Code installs its hooks with the MCP entry (question 16 of section 6.10).
    // A refused hook edit (no installation, a shared folder) does not undo the MCP entry; it is reported.
    let hooks = (agent == Agent::Claude).then(|| {
        hooks(inputs, "install", false).unwrap_or_else(|line| json!({"skipped": line.message}))
    });
    Ok(json!({
        "schema": 1,
        "client": agent.name(),
        "scope": scope,
        "file": file,
        "serverKey": server_key,
        "url": url,
        "configuredScope": configured_scope,
        "changed": changed,
        "manual": manual,
        "hooks": hooks,
    }))
}

/// Claude Code's user settings file, where its hooks live: `CLAUDE_CONFIG_DIR`, else `~/.claude`.
fn claude_settings_file() -> Result<PathBuf, ErrorLine> {
    let env = user_env();
    let folder = match (env.claude_config_dir, env.home) {
        (Some(dir), _) => PathBuf::from(dir),
        (None, Some(home)) => PathBuf::from(home).join(".claude"),
        (None, None) => return Err(refused("no home folder for Claude Code's user settings")),
    };
    Ok(folder.join("settings.json"))
}

/// The `airkctl` hook entries may name: the verified installation's own, at its stable path, so an
/// upgrade in place keeps every entry valid. A development build writes itself only when asked.
fn hook_airkctl(inputs: &Inputs<'_>, development: bool) -> Result<PathBuf, ErrorLine> {
    if development {
        return Ok(inputs.airkctl.to_path_buf());
    }
    match crate::install::discover() {
        crate::install::Discovery::Verified(verified) => {
            Ok(PathBuf::from(&verified.record.executables.airkctl.path))
        }
        _ => Err(refused(
            "Hook entries name only the installed airkctl, and no verified AIRK installation was found.              Install AIRK, or pass --development to write this airkctl's path.",
        )),
    }
}

/// `agents hooks install|repair|remove|status` for Claude Code, at user level (decision A7).
/// `repair` rewrites AIRK's entries to the current command only when some are present, which is
/// what the installer runs after an install or upgrade; it never adds entries nobody connected.
pub(crate) fn hooks(
    inputs: &Inputs<'_>,
    action: &str,
    development: bool,
) -> Result<Value, ErrorLine> {
    let file = claude_settings_file()?;
    let read = || match std::fs::read_to_string(&file) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(refused(error)),
    };
    if action == "remove" {
        // Removal never needs an installation: an entry may name a deleted airkctl.
        if !config::hooks::status(&read()?, "")
            .map_err(refused)?
            .iter()
            .any(|row| row.installed)
        {
            return Ok(
                json!({"schema": 1, "client": "claude", "file": file, "action": action, "changed": false}),
            );
        }
        let changed = config::edit_file_for(
            config::EditOperation::Remove,
            &file,
            None,
            false,
            |source| config::hooks::remove(source.unwrap_or("")),
        )
        .map_err(|error| edit_failed_at(error, &file, None))?;
        return Ok(
            json!({"schema": 1, "client": "claude", "file": file, "action": action, "changed": changed}),
        );
    }
    let airkctl = hook_airkctl(inputs, development)?
        .to_string_lossy()
        .into_owned();
    let command = config::hooks::command(&airkctl);
    let events = config::hooks::status(&read()?, &airkctl).map_err(refused)?;
    match action {
        "status" => {
            return Ok(
                json!({"schema": 1, "client": "claude", "file": file, "command": command, "events": events}),
            );
        }
        "repair" if !events.iter().any(|row| row.installed) => {
            return Ok(
                json!({"schema": 1, "client": "claude", "file": file, "command": command, "action": action,
                             "changed": false, "reason": "no AIRK hook entries to repair"}),
            );
        }
        "repair" | "install" => {}
        _ => {
            return Err(refused(
                "hooks action must be install, repair, remove or status",
            ));
        }
    }
    let changed = config::edit_file_for(
        config::EditOperation::Connect,
        &file,
        None,
        action == "install",
        |source| {
            // The settings file of this installation's control root (decision A14).
            let settings = airk_core::agent_assist::settings::Store::new(
                inputs.control.join(airk_core::agent_assist::settings::SETTINGS_FILE),
            )
            .resolve(Some(""), None)
            .settings;
            config::hooks::install_with(source.unwrap_or(""), &airkctl, &|event| settings.hook_timeout(event))
        },
    )
    .map_err(|error| edit_failed_at(error, &file, None))?;
    Ok(
        json!({"schema": 1, "client": "claude", "file": file, "command": command, "action": action, "changed": changed}),
    )
}

fn project_root_of(entry: &config::Entry, inputs: &Inputs<'_>) -> Option<PathBuf> {
    (entry.scope == Scope::Project)
        .then(|| {
            inputs
                .projects
                .iter()
                .find(|root| Path::new(&entry.file).starts_with(root))
                .cloned()
        })
        .flatten()
}

/// `agents repair` (U110): rewrite every recognized connectable HTTPS entry
/// that names another endpoint or still carries legacy credential fields to
/// the URL-only form, and raise a healthy Codex entry's `tool_timeout_sec`
/// that is below Answer's ceiling (final plan 12.4; its action reports
/// `"toolTimeoutSec"`). `_replacement` (`--connection-id`) is ignored:
/// connections no longer exist.
pub fn repair(inputs: &Inputs<'_>, _replacement: Option<Incarnation>) -> Result<Value, ErrorLine> {
    let report = report(inputs);
    let url = endpoint_url(inputs)
        .ok_or_else(|| refused("the AIRK service's HTTPS endpoint is not available"))?;
    let mut actions = Vec::new();
    for entry in &report.entries {
        let Some(status) = entry.status else { continue };
        let stale = matches!(
            status,
            Class::HttpsEndpointMismatch
                | Class::HttpsUnknownConnection
                | Class::HttpsHelperMissing
        );
        let target = Target {
            container_path: entry.container_path.clone(),
            server_key: entry.server_key.clone(),
        };
        // A healthy Codex entry is read first and edited only when its tool
        // timeout is short, so unaffected entries see no edit attempt.
        let short_timeout = !stale
            && status == Class::Ok
            && entry.agent == Agent::Codex
            && std::fs::read_to_string(&entry.file)
                .is_ok_and(|source| config::codex_timeout_short(entry.agent, &source, &target));
        if !(stale || short_timeout) || !entry.agent.connectable() {
            continue;
        }
        let root = project_root_of(entry, inputs);
        let outcome = config::edit_file_for(
            config::EditOperation::Repair,
            Path::new(&entry.file),
            root.as_deref(),
            false,
            |source| {
                config::repair(
                    entry.agent,
                    entry.scope,
                    source.ok_or("configuration file disappeared")?,
                    &target,
                    &url,
                )
            },
        );
        actions.push(json!({
            "file": entry.file,
            "serverKey": entry.server_key,
            "problem": status,
            "connectionId": entry.connection_id,
            "url": url,
            "changed": outcome.as_ref().ok(),
            "error": outcome.err().map(|error| error.to_string()),
        }));
        if short_timeout && let Some(action) = actions.last_mut() {
            action["toolTimeoutSec"] = json!(config::CODEX_TOOL_TIMEOUT_SEC);
        }
    }
    Ok(json!({"schema": 1, "actions": actions, "blockers": report.blockers}))
}

/// `agents remove`: delete exact selected rows, entries naming `connection`,
/// or all recognized AIRK entries when neither selector is supplied.
/// Other servers, comments and policies stay.
pub fn remove(
    inputs: &Inputs<'_>,
    connection: Option<Incarnation>,
    selected: &[config::Entry],
) -> Result<Value, ErrorLine> {
    let report = report(inputs);
    let entries = selected_entries(&report.entries, connection, selected)?;
    let mut actions = Vec::new();
    for entry in entries {
        let target = Target {
            container_path: entry.container_path.clone(),
            server_key: entry.server_key.clone(),
        };
        let root = project_root_of(entry, inputs);
        let outcome = config::edit_file_for(
            config::EditOperation::Remove,
            Path::new(&entry.file),
            root.as_deref(),
            false,
            |source| {
                let source = source.ok_or("configuration file disappeared")?;
                if !selected.is_empty() {
                    observe(inputs, |observations| {
                        config::revalidate_entry(source, entry, observations)
                    })?;
                }
                config::remove(entry.agent, entry.scope, source, &target)
            },
        );
        actions.push(json!({
            "file": entry.file,
            "serverKey": entry.server_key,
            "connectionId": entry.connection_id,
            "changed": outcome.as_ref().ok(),
            "error": outcome.err().map(|error| error.to_string()),
        }));
    }
    Ok(json!({"schema": 1, "actions": actions, "blockers": report.blockers}))
}

fn same_target(left: &config::Entry, right: &config::Entry) -> bool {
    left.agent == right.agent
        && left.scope == right.scope
        && left.file == right.file
        && left.container_path == right.container_path
        && left.server_key == right.server_key
}

fn selected_entries<'a>(
    current: &'a [config::Entry],
    connection: Option<Incarnation>,
    selected: &'a [config::Entry],
) -> Result<Vec<&'a config::Entry>, ErrorLine> {
    if selected.is_empty() {
        return Ok(current
            .iter()
            .filter(|entry| connection.is_none() || entry.connection_id == connection)
            .collect());
    }
    if connection.is_some() {
        return Err(refused("--entry conflicts with --connection-id"));
    }
    for (index, expected) in selected.iter().enumerate() {
        if selected[..index]
            .iter()
            .any(|previous| same_target(previous, expected))
        {
            return Err(refused("duplicate selected agent entry"));
        }
        let matches: Vec<_> = current
            .iter()
            .filter(|entry| same_target(entry, expected))
            .collect();
        if matches.len() != 1 || matches[0] != expected {
            return Err(refused(format!(
                "selected agent entry changed, disappeared or is outside scope: {} / {}",
                expected.file, expected.server_key
            )));
        }
    }
    Ok(selected.iter().collect())
}

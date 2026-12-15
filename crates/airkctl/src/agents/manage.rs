// SPDX-License-Identifier: Apache-2.0
//! `agents list`, `connect`, `repair` and `remove` (split steps 3e.6–3e.8):
//! the command layer over `config`. The service supplies the M15a endpoint
//! URL; `airk` reads and writes the files as the invoking user (§6.4). The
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
        config::EditFailureKind::RecoveryCopyUnavailable => {
            (ExitClass::Refused, "agent_config_edit_refused")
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
        config::EditFailureKind::RecoveryCopyUnavailable => {
            airk_core::agent_manual::AgentConfigRefusalReason::RecoveryCopyUnavailable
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

fn annotate_edit_failure(action: &mut Value, error: Option<&config::EditFailure>) {
    use airk_core::agent_manual::AgentConfigRefusalReason;
    let Some(error) = error else { return };
    let reason = match error.kind {
        config::EditFailureKind::RecoveryCopyUnavailable => {
            AgentConfigRefusalReason::RecoveryCopyUnavailable
        }
        config::EditFailureKind::ConflictRetained => AgentConfigRefusalReason::ConflictRetained,
        config::EditFailureKind::OutcomeUnknown => AgentConfigRefusalReason::OutcomeUnknown,
        config::EditFailureKind::Refused => return,
    };
    action["reason"] = serde_json::to_value(reason).expect("agent refusal reason is serializable");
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
    /// The installed `airk`: the command Claude Code's hooks run (decision A7).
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

fn include_recovery(result: &mut Value, recovery: Option<&Path>) {
    if let Some(path) = recovery {
        let directory = config::display_recovery_path(
            path.parent()
                .expect("retained copy has a transaction folder"),
        );
        let path = config::display_recovery_path(path);
        result["recovery"] = json!({
            "path": path,
            "message": format!(
                "The recovery copy at {} holds your earlier settings. When you no longer need the copy, you can delete its folder at {}.",
                path.display(),
                directory.display()
            ),
        });
    }
}

fn connect_hook_result(result: Result<Value, ErrorLine>) -> Value {
    result.unwrap_or_else(|line| {
        let mut outcome = line.native.unwrap_or_else(|| json!({}));
        outcome["skipped"] = json!(line.message);
        outcome
    })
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
    let admission = config::preflight_edit(&file, scope == Scope::User);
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
    let edit = config::edit_file_for(
        config::EditOperation::Connect,
        &file,
        (scope == Scope::Project).then_some(project.as_path()),
        true,
        |source| config::connect_scoped(agent, scope, source, server_key, &url, configured_scope),
    )
    .map_err(|error| edit_failed_at(error, &file, manual.as_ref()))?;
    // Connecting a client installs its hooks at user level with the MCP entry (questions 16 and 17
    // of section 6.10; Copilot's hooks serve its CLI and VS Code alike). A refused hook edit (no
    // installation, a shared folder) does not undo the MCP entry; it is reported.
    let hooks = connect_hook_result(hooks(inputs, "install", false, Some(hook_flavor(client))));
    let mut result = json!({
        "schema": 1,
        "client": agent.name(),
        "scope": scope,
        "file": file,
        "serverKey": server_key,
        "url": url,
        "configuredScope": configured_scope,
        "changed": edit.changed,
        "manual": manual,
        "hooks": hooks,
    });
    include_recovery(&mut result, edit.recovery.as_deref());
    Ok(result)
}

/// The client `agents connect --client <client>` installs hooks for.
pub(crate) fn hook_flavor(client: super::Client) -> config::hooks::HookFlavor {
    match client {
        super::Client::Claude => config::hooks::HookFlavor::Claude,
        super::Client::Codex => config::hooks::HookFlavor::Codex,
        // VS Code's Copilot agent and Copilot's CLI share one hook runtime and its user settings.
        super::Client::Vscode => config::hooks::HookFlavor::Copilot,
    }
}

fn flavor_name(flavor: config::hooks::HookFlavor) -> &'static str {
    match flavor {
        config::hooks::HookFlavor::Claude => "claude",
        config::hooks::HookFlavor::Codex => "codex",
        config::hooks::HookFlavor::Copilot => "copilot",
    }
}

/// The user-level file holding a client's hooks: Claude Code's `settings.json`
/// (`CLAUDE_CONFIG_DIR`, else `~/.claude`), Codex's `hooks.json` (`CODEX_HOME`, else `~/.codex`) and
/// Copilot's `settings.json` (`COPILOT_HOME`, else `~/.copilot`), which its CLI and VS Code read.
fn hook_file(
    flavor: config::hooks::HookFlavor,
    env: UserEnv,
    copilot_home: Option<String>,
) -> Result<PathBuf, ErrorLine> {
    let (own, folder, file) = match flavor {
        config::hooks::HookFlavor::Claude => (env.claude_config_dir, ".claude", "settings.json"),
        config::hooks::HookFlavor::Codex => (env.codex_home, ".codex", "hooks.json"),
        config::hooks::HookFlavor::Copilot => (copilot_home, ".copilot", "settings.json"),
    };
    let folder = match (own, env.home) {
        (Some(dir), _) => PathBuf::from(dir),
        (None, Some(home)) => PathBuf::from(home).join(folder),
        (None, None) => {
            return Err(refused(format!(
                "no home folder for {}'s user configuration",
                flavor_name(flavor)
            )));
        }
    };
    if !folder.is_absolute() {
        return Err(refused(format!(
            "{}'s user configuration requires an absolute home folder",
            flavor_name(flavor)
        )));
    }
    Ok(folder.join(file))
}

/// The `airk` hook entries may name: the verified installation's own, at its stable path, so an
/// upgrade in place keeps every entry valid. A development build writes itself only when asked.
fn hook_airkctl(inputs: &Inputs<'_>, development: bool) -> Result<PathBuf, ErrorLine> {
    if development {
        return Ok(inputs.airkctl.to_path_buf());
    }
    match crate::install::discover() {
        crate::install::Discovery::Verified(verified) => Ok(verified.airkctl),
        _ => Err(refused(
            "Hook entries name only the installed airk, and no verified AIRK installation was found.              Install AIRK, or pass --development to write this airk's path.",
        )),
    }
}

/// `agents hooks install|repair|remove|status` at user level (decision A7). With a client, that
/// client's result; without one, `install` is Claude Code's (as before Phase 6) and the other
/// actions run for every client, each result listed under `clients` with its own refusal.
/// Windows setup selects each client separately so its log identifies a refused edit. `repair` rewrites
/// AIRK's entries to the current command and limits only where some are present; it never adds
/// entries nobody connected.
pub(crate) fn hooks(
    inputs: &Inputs<'_>,
    action: &str,
    development: bool,
    client: Option<config::hooks::HookFlavor>,
) -> Result<Value, ErrorLine> {
    if !matches!(action, "install" | "repair" | "remove" | "status") {
        return Err(refused(
            "hooks action must be install, repair, remove or status",
        ));
    }
    match client {
        Some(flavor) => hooks_for(inputs, action, development, flavor),
        None if action == "install" => hooks_for(
            inputs,
            action,
            development,
            config::hooks::HookFlavor::Claude,
        ),
        None => {
            let clients: Vec<Value> = config::hooks::HookFlavor::ALL
                .into_iter()
                .map(|flavor| {
                    hooks_for(inputs, action, development, flavor).unwrap_or_else(|line| {
                        json!({"schema": 1, "client": flavor_name(flavor), "action": action, "skipped": line.message})
                    })
                })
                .collect();
            Ok(json!({"schema": 1, "action": action, "clients": clients}))
        }
    }
}

/// Bind the ownership decision to the same bytes the atomic editor reviews.
/// A concurrent disconnect or deletion must win over an earlier repair observation.
fn checked_hook_source<'a>(
    observed: Option<&str>,
    current: Option<&'a str>,
) -> Result<&'a str, String> {
    if observed != current {
        return Err("Hook configuration changed after inspection; run the command again.".into());
    }
    Ok(current.unwrap_or_default())
}

fn hooks_for(
    inputs: &Inputs<'_>,
    action: &str,
    development: bool,
    flavor: config::hooks::HookFlavor,
) -> Result<Value, ErrorLine> {
    let copilot_home = std::env::var("COPILOT_HOME")
        .ok()
        .filter(|value| !value.is_empty());
    let file = hook_file(flavor, user_env(), copilot_home)?;
    hooks_at(inputs, action, development, flavor, &file)
}

pub(crate) fn remove_all_hooks() -> (Value, Option<ErrorLine>) {
    let copilot_home = std::env::var("COPILOT_HOME")
        .ok()
        .filter(|value| !value.is_empty());
    remove_hooks_in(&user_env(), copilot_home.as_deref())
}

fn remove_hooks_in(env: &UserEnv, copilot_home: Option<&str>) -> (Value, Option<ErrorLine>) {
    report_hook_removals(|flavor| {
        let file = hook_file(flavor, env.clone(), copilot_home.map(str::to_owned))?;
        remove_hooks_at(flavor, &file).map_err(|mut error| {
            error.native.get_or_insert_with(|| json!({}))["file"] = json!(file);
            error
        })
    })
}

/// Continue across all clients and preserve the full native failure of each edit.
pub(crate) fn report_hook_removals(
    mut remove: impl FnMut(config::hooks::HookFlavor) -> Result<Value, ErrorLine>,
) -> (Value, Option<ErrorLine>) {
    use airk_core::{agent_assist::hook::HookClient, workbench_owner::agent_catalog::AGENTS};
    use config::hooks::HookFlavor;

    let mut roster: Vec<_> = AGENTS
        .iter()
        .filter_map(|agent| agent.hook_client)
        .collect();
    roster.sort_unstable();
    let mut failure: Option<ErrorLine> = None;
    let clients: Vec<_> = roster
        .into_iter()
        .map(|client| {
            let flavor = match client {
                HookClient::ClaudeCode => HookFlavor::Claude,
                HookClient::Codex => HookFlavor::Codex,
                HookClient::Copilot => HookFlavor::Copilot,
            };
            match remove(flavor) {
                Ok(value) => value,
                Err(error) => {
                    if failure.as_ref().is_none_or(|prior| {
                        prior.class != ExitClass::OutcomeUnknown
                            && error.class == ExitClass::OutcomeUnknown
                    }) {
                        failure = Some(error.clone());
                    }
                    let file = error.native.as_ref().and_then(|detail| detail.get("file"));
                    json!({"schema": 1, "client": flavor_name(flavor), "action": "remove",
                           "file": file, "skipped": error.message, "error": error})
                }
            }
        })
        .collect();
    (
        json!({"schema": 1, "action": "remove-all", "clients": clients}),
        failure,
    )
}

fn remove_hooks_at(flavor: config::hooks::HookFlavor, file: &Path) -> Result<Value, ErrorLine> {
    let name = flavor_name(flavor);
    let observed = config::read_config(file).map_err(refused)?;
    let text = observed.as_deref().unwrap_or_default();
    // An entry may name an airk installation that has already been removed.
    let installed = config::hooks::status(flavor, text, "", &config::hooks::Wanted::compiled())
        .map_err(refused)?
        .iter()
        .any(|row| row.installed);
    let edit = if installed {
        config::edit_file_for(config::EditOperation::Remove, file, None, false, |source| {
            let source = checked_hook_source(observed.as_deref(), source)?;
            config::hooks::remove(flavor, source)
        })
        .map_err(|error| edit_failed_at(error, file, None))?
    } else {
        Default::default()
    };
    let mut result = json!({"schema": 1, "client": name, "file": file, "action": "remove",
                            "changed": edit.changed});
    include_recovery(&mut result, edit.recovery.as_deref());
    Ok(result)
}

pub(crate) fn hooks_at(
    inputs: &Inputs<'_>,
    action: &str,
    development: bool,
    flavor: config::hooks::HookFlavor,
    file: &Path,
) -> Result<Value, ErrorLine> {
    if action == "remove" {
        return remove_hooks_at(flavor, file);
    }
    let name = flavor_name(flavor);
    let observed = config::read_config(file).map_err(refused)?;
    let text = observed.as_deref().unwrap_or_default();
    let airkctl = hook_airkctl(inputs, development)?
        .to_string_lossy()
        .into_owned();
    // Read event time limits from this installation's settings (decision A14).
    let settings = airk_core::agent_assist::settings::Store::new(
        inputs
            .control
            .join(airk_core::agent_assist::settings::SETTINGS_FILE),
    )
    .resolve(Some(""), None)
    .settings;
    let timeout_of = |event: &str| settings.hook_timeout(event);
    let wanted = config::hooks::Wanted {
        timeout_of: &timeout_of,
    };
    let command = config::hooks::command(flavor, &airkctl, flavor.events()[0].name);
    let events = config::hooks::status(flavor, text, &airkctl, &wanted).map_err(refused)?;
    match action {
        "status" => {
            return Ok(
                json!({"schema": 1, "client": name, "file": file, "command": command, "events": events}),
            );
        }
        "repair" if !events.iter().any(|row| row.installed) => {
            return Ok(
                json!({"schema": 1, "client": name, "file": file, "command": command, "action": action,
                       "changed": false, "reason": "no AIRK hook entries to repair"}),
            );
        }
        _ => {}
    }
    let edit = config::edit_file_for(
        if action == "repair" {
            config::EditOperation::Repair
        } else {
            config::EditOperation::Connect
        },
        file,
        None,
        action == "install",
        |source| {
            let source = checked_hook_source(observed.as_deref(), source)?;
            config::hooks::install_with(flavor, source, &airkctl, &wanted)
        },
    )
    .map_err(|error| edit_failed_at(error, file, None))?;
    let mut result = json!({"schema": 1, "client": name, "file": file, "command": command,
                            "action": action, "changed": edit.changed});
    include_recovery(&mut result, edit.recovery.as_deref());
    if edit.changed && flavor == config::hooks::HookFlavor::Codex {
        // Codex trusts a hook by its hash and skips a new or changed one until the user trusts it.
        result["trust"] = json!(
            "Codex runs these hooks only after you review and trust them: run /hooks in Codex."
        );
    }
    Ok(result)
}

fn project_root_of<'a>(
    entry: &config::Entry,
    inputs: &'a Inputs<'_>,
) -> Result<Option<&'a Path>, config::EditFailure> {
    if entry.scope == Scope::User {
        return Ok(None);
    }
    inputs
        .projects
        .iter()
        .find(|root| Path::new(&entry.file).starts_with(root))
        .map(|root| Some(root.as_path()))
        .ok_or_else(|| {
            "Project configuration no longer belongs to a reviewed project folder.".into()
        })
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
        let outcome = project_root_of(entry, inputs).and_then(|root| {
            config::edit_file_for(
                config::EditOperation::Repair,
                Path::new(&entry.file),
                root,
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
            )
        });
        let mut action = json!({
            "file": entry.file,
            "serverKey": entry.server_key,
            "problem": status,
            "connectionId": entry.connection_id,
            "url": url,
            "changed": outcome.as_ref().ok().map(|edit| edit.changed),
            "error": outcome.as_ref().err().map(|error| error.to_string()),
        });
        annotate_edit_failure(&mut action, outcome.as_ref().err());
        include_recovery(
            &mut action,
            outcome.ok().and_then(|edit| edit.recovery).as_deref(),
        );
        actions.push(action);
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
        let outcome = project_root_of(entry, inputs).and_then(|root| {
            config::edit_file_for(
                config::EditOperation::Remove,
                Path::new(&entry.file),
                root,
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
            )
        });
        let mut action = json!({
            "file": entry.file,
            "serverKey": entry.server_key,
            "connectionId": entry.connection_id,
            "changed": outcome.as_ref().ok().map(|edit| edit.changed),
            "error": outcome.as_ref().err().map(|error| error.to_string()),
        });
        annotate_edit_failure(&mut action, outcome.as_ref().err());
        include_recovery(
            &mut action,
            outcome.ok().and_then(|edit| edit.recovery).as_deref(),
        );
        actions.push(action);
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

#[cfg(test)]
mod retained_action_tests {
    use super::{Inputs, config, remove};
    use serde_json::{Value, json};
    use std::{fs, path::Path};

    const ORIGINAL: &str = r#"{"mcpServers":{"airk":{"command":"airk"}},"keep":true}"#;
    const CONCURRENT: &str =
        r#"{"mcpServers":{"airk":{"command":"airk"}},"keep":"later user edit"}"#;

    fn removal_inputs(root: &Path) -> Inputs<'_> {
        Inputs {
            control: root,
            version: env!("CARGO_PKG_VERSION"),
            airkctl: root,
            projects: vec![root.to_path_buf()],
            user: false,
        }
    }

    fn assert_unconfirmed_action(result: Value, file: &Path, expected: &str, message: &str) {
        let mut receipts = fs::read_dir(file.parent().unwrap().join(".airk/agent-edits/v1"))
            .unwrap()
            .map(|entry| entry.unwrap().path().join("receipt.json"))
            .filter(|receipt| receipt.is_file());
        let receipt = receipts.next().expect("one retained receipt");
        assert!(receipts.next().is_none());
        let error = result["actions"][0]["error"]
            .as_str()
            .expect("native error text");
        assert!(error.starts_with(message), "{error}");
        assert!(error.contains(&receipt.display().to_string()), "{error}");
        assert_eq!(
            result,
            json!({"schema":1,"actions":[{
                "file":file,"serverKey":"airk","connectionId":null,"changed":null,
                "error":error,"reason":expected
            }],"blockers":[]})
        );
        let current: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(current["keep"], true);
        assert!(current["mcpServers"].get("airk").is_none());
    }

    #[test]
    fn remove_reports_conflict_retained_with_its_receipt_and_no_recovery_claim() {
        if !airk_ipc::test_support::enter_isolated_git_test() {
            return;
        }
        let fixture = config::EditableFixture::new();
        let file = fixture.path().join(".mcp.json");
        fs::write(&file, ORIGINAL).unwrap();
        let result = config::with_before_publish(
            |path| fs::write(path, CONCURRENT).unwrap(),
            || remove(&removal_inputs(fixture.path()), None, &[]),
        )
        .unwrap();
        assert_unconfirmed_action(
            result,
            &file,
            "conflict_retained",
            "The proposed edit was published",
        );
    }

    #[test]
    fn remove_reports_outcome_unknown_when_final_receipt_fails() {
        if !airk_ipc::test_support::enter_isolated_git_test() {
            return;
        }
        let fixture = config::EditableFixture::new();
        let file = fixture.path().join(".mcp.json");
        fs::write(&file, ORIGINAL).unwrap();
        let result = config::with_final_record_failure(|| {
            remove(&removal_inputs(fixture.path()), None, &[])
        })
        .unwrap();
        assert_unconfirmed_action(
            result,
            &file,
            "outcome_unknown",
            "Configuration edit outcome is unknown.",
        );
    }
}

#[cfg(test)]
mod hook_transaction_tests {
    use super::{UserEnv, checked_hook_source, config::hooks::HookFlavor, hook_file};

    #[test]
    fn connect_retains_the_hook_edit_refusal() {
        use super::{ErrorLine, ExitClass, connect_hook_result, json};
        for (reason, class) in [
            ("automatic_policy", ExitClass::Refused),
            ("recovery_copy_unavailable", ExitClass::Refused),
            ("conflict_retained", ExitClass::Refused),
            ("outcome_unknown", ExitClass::OutcomeUnknown),
        ] {
            let mut line = ErrorLine::new(
                class,
                "fixture_error",
                false,
                "Hook configuration edit failed.",
            );
            line.native = Some(json!({
                "reason": reason, "detail": "Inspect the hook edit receipt.",
                "file": "C:/Fixture/hooks.json", "manual": null
            }));
            assert_eq!(
                connect_hook_result(Err(line)),
                json!({
                    "skipped": "Hook configuration edit failed.",
                    "reason": reason, "detail": "Inspect the hook edit receipt.",
                    "file": "C:/Fixture/hooks.json", "manual": null
                })
            );
        }
    }

    #[test]
    fn relative_client_homes_and_relative_fallback_home_are_refused() {
        let relative = Some(".local-agent".to_owned());
        for flavor in HookFlavor::ALL {
            let env = UserEnv {
                home: relative.clone(),
                ..Default::default()
            };
            assert!(hook_file(flavor, env, None).is_err());
            let env = UserEnv {
                claude_config_dir: relative.clone(),
                codex_home: relative.clone(),
                home: Some(std::env::current_dir().unwrap().display().to_string()),
                ..Default::default()
            };
            assert!(hook_file(flavor, env, relative.clone()).is_err());
        }
    }

    #[test]
    fn remove_all_hooks_continues_after_a_client_refuses() {
        if !airk_ipc::test_support::enter_isolated_git_test() {
            return;
        }
        use super::{config::hooks, remove_hooks_in};
        use std::fs;
        let home = super::config::EditableFixture::new();
        let env = UserEnv {
            home: Some(home.path().to_str().unwrap().to_owned()),
            ..Default::default()
        };
        for (flavor, relative) in [
            (HookFlavor::Claude, ".claude/settings.json"),
            (HookFlavor::Copilot, ".copilot/settings.json"),
        ] {
            let file = home.path().join(relative);
            fs::create_dir(file.parent().unwrap()).unwrap();
            let source = hooks::install_with(
                flavor,
                r#"{"keep":true}"#,
                "/fictional/deleted-airk/airk",
                &hooks::Wanted::compiled(),
            )
            .unwrap();
            fs::write(file, source).unwrap();
        }
        let codex_file = home.path().join(".codex/hooks.json");
        fs::create_dir(codex_file.parent().unwrap()).unwrap();
        fs::write(&codex_file, r#"{"hooks": invalid}"#).unwrap();

        let (report, failure) = remove_hooks_in(&env, None);
        assert_eq!(failure.unwrap().class, crate::contract::ExitClass::Refused);
        assert_eq!(report["action"], "remove-all");
        let rows = report["clients"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| row["client"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["claude", "codex", "copilot"]
        );
        assert_eq!(rows[0]["changed"], true, "{}", rows[0]);
        assert_eq!(rows[2]["changed"], true, "{}", rows[2]);
        for row in [&rows[0], &rows[2]] {
            let copy = row["recovery"]["path"].as_str().unwrap();
            assert!(std::path::Path::new(copy).is_absolute());
            assert!(row["recovery"]["message"].as_str().unwrap().contains(copy));
            assert!(fs::read_to_string(copy).unwrap().contains("deleted-airk"));
        }
        assert!(rows[1].get("recovery").is_none());
        assert_eq!(rows[1]["file"].as_str(), codex_file.to_str());
        assert!(
            rows[1]["skipped"]
                .as_str()
                .is_some_and(|reason| reason.contains("invalid JSON configuration"))
        );
        assert_eq!(
            fs::read_to_string(&codex_file).unwrap(),
            r#"{"hooks": invalid}"#
        );
        for relative in [".claude/settings.json", ".copilot/settings.json"] {
            let contents = fs::read_to_string(home.path().join(relative)).unwrap();
            let value: serde_json::Value = serde_json::from_str(&contents).unwrap();
            assert_eq!(value["keep"], true);
            assert!(!contents.contains("deleted-airk"));
        }
        fs::remove_file(codex_file).unwrap();
        let (report, failure) = remove_hooks_in(&env, None);
        assert!(failure.is_none());
        assert!(
            report["clients"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["changed"] == false && row.get("recovery").is_none())
        );
    }

    #[test]
    fn stale_hook_decision_refuses_a_concurrent_disconnect_or_deletion() {
        let text = r#"{"hooks":{"SessionStart":[]}}"#;
        let connected = Some(text);
        assert!(checked_hook_source(connected, Some("{}")).is_err());
        assert!(checked_hook_source(connected, None).is_err());
        assert!(checked_hook_source(None, Some("")).is_err());
        assert_eq!(checked_hook_source(None, None).unwrap(), "");
        assert_eq!(checked_hook_source(connected, connected).unwrap(), text);
    }
}

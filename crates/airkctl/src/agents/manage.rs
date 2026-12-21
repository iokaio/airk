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
    use airk_core::agent_manual::AgentConfigRefusalReason;
    let (class, code, reason) = match error.kind {
        config::EditFailureKind::OutcomeUnknown => (
            ExitClass::OutcomeUnknown,
            "agent_config_edit_outcome_unknown",
            AgentConfigRefusalReason::OutcomeUnknown,
        ),
        config::EditFailureKind::Refused
        | config::EditFailureKind::Unfinished
        | config::EditFailureKind::Changed => (
            ExitClass::Refused,
            "agent_config_edit_refused",
            AgentConfigRefusalReason::AutomaticPolicy,
        ),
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
    if error.is_some_and(|error| error.kind == config::EditFailureKind::OutcomeUnknown) {
        action["reason"] = json!(airk_core::agent_manual::AgentConfigRefusalReason::OutcomeUnknown);
    }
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
    configured_scope: Option<&str>,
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
    let entry = manual_entry(client, scope, &file, server_key, url, configured_scope)?;
    serde_json::to_value(entry).map_err(refused)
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
    /// Project folders to check (absolute).
    pub projects: Vec<PathBuf>,
    /// Include this user's agent configuration files.
    pub user: bool,
}

/// The live endpoint URL, when the service answers.
fn endpoint_url(inputs: &Inputs<'_>) -> Option<String> {
    crate::agents::endpoint(inputs.control, inputs.version)
        .ok()
        .and_then(|endpoint| endpoint["url"].as_str().map(str::to_owned))
}

fn observe<T>(url: Option<&str>, read: impl FnOnce(&Observations<'_>) -> T) -> T {
    let observations = Observations {
        endpoint_url: url,
        path_exists: &config::path_exists,
        verified_launchers: &[],
        windows: cfg!(windows),
    };
    read(&observations)
}

/// Classify every recognized entry in the selected files.
pub fn report(inputs: &Inputs<'_>) -> config::Report {
    report_at(inputs, endpoint_url(inputs).as_deref())
}

/// As [`report`], with the endpoint URL the command already asked for. One
/// answer serves the whole command, so it never mixes two service instances.
fn report_at(inputs: &Inputs<'_>, url: Option<&str>) -> config::Report {
    observe(url, |observations| {
        let (user_files, mut blockers) = if inputs.user {
            config::expand_user_files(&config::user_locations(
                Platform::host(),
                &UserEnv::of_process(),
            ))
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
        Scope::User => config::user_locations(Platform::host(), &UserEnv::of_process())
            .files
            .into_iter()
            .find(|(known, _)| *known == agent)
            .map(|(_, path)| PathBuf::from(path))
            .ok_or_else(|| refused("this user's configuration folder is unavailable")),
    }
}

/// `agents connect` (U110): write the entry naming the live endpoint URL
/// and, with `--scope`, the `X-AIRK-Scope` header naming the index set or index the agent reads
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
    let changed = config::edit_file(
        &file,
        (scope == Scope::Project).then_some(project.as_path()),
        true,
        |source| config::connect_scoped(agent, scope, source, server_key, &url, configured_scope),
    )
    .map_err(|error| edit_failed_at(error, &file, manual.as_ref()))?;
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
        "hooks": {"skipped": "AIRK activity recording hooks have been retired."},
    }))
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

/// Remove predecessor user-level hook entries of every client.
pub(crate) fn remove_all_hooks() -> (Value, Option<ErrorLine>) {
    let env = UserEnv::of_process();
    remove_hooks_in(&env, env.copilot_home.as_deref())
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
    let changed = if installed {
        config::edit_file(file, None, false, |source| {
            let source = checked_hook_source(observed.as_deref(), source)?;
            config::hooks::remove(flavor, source)
        })
        .map_err(|error| edit_failed_at(error, file, None))?
    } else {
        false
    };
    Ok(json!({"schema": 1, "client": name, "file": file, "action": "remove", "changed": changed}))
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
    let url = endpoint_url(inputs)
        .ok_or_else(|| refused("the AIRK service's HTTPS endpoint is not available"))?;
    let report = report_at(inputs, Some(&url));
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
            && config::read_config(Path::new(&entry.file)).is_ok_and(|source| {
                source.is_some_and(|text| config::codex_timeout_short(entry.agent, &text, &target))
            });
        if !(stale || short_timeout) || !entry.agent.connectable() {
            continue;
        }
        let outcome = project_root_of(entry, inputs).and_then(|root| {
            config::edit_file(Path::new(&entry.file), root, false, |source| {
                config::repair(
                    entry.agent,
                    entry.scope,
                    source.ok_or("configuration file disappeared")?,
                    &target,
                    &url,
                )
            })
        });
        let mut action = json!({
            "file": entry.file,
            "serverKey": entry.server_key,
            "problem": status,
            "connectionId": entry.connection_id,
            "url": url,
            "changed": outcome.as_ref().ok(),
            "error": outcome.as_ref().err().map(|error| error.to_string()),
        });
        annotate_edit_failure(&mut action, outcome.as_ref().err());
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
    let url = endpoint_url(inputs);
    let report = report_at(inputs, url.as_deref());
    let entries = selected_entries(&report.entries, connection, selected)?;
    let mut actions = Vec::new();
    for entry in entries {
        let target = Target {
            container_path: entry.container_path.clone(),
            server_key: entry.server_key.clone(),
        };
        let outcome = project_root_of(entry, inputs).and_then(|root| {
            config::edit_file(Path::new(&entry.file), root, false, |source| {
                let source = source.ok_or("configuration file disappeared")?;
                if !selected.is_empty() {
                    observe(url.as_deref(), |observations| {
                        config::revalidate_entry(source, entry, observations)
                    })?;
                }
                config::remove(entry.agent, entry.scope, source, &target)
            })
        });
        let mut action = json!({
            "file": entry.file,
            "serverKey": entry.server_key,
            "connectionId": entry.connection_id,
            "changed": outcome.as_ref().ok(),
            "error": outcome.as_ref().err().map(|error| error.to_string()),
        });
        annotate_edit_failure(&mut action, outcome.as_ref().err());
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
mod action_tests {
    use super::{Inputs, config, remove, repair, report};
    use serde_json::{Value, json};
    use std::{fs, path::Path};

    const ORIGINAL: &str = r#"{"mcpServers":{"airk":{"command":"airk"}},"keep":true}"#;
    const CONCURRENT: &str =
        r#"{"mcpServers":{"airk":{"command":"airk"}},"keep":"later user edit"}"#;

    fn removal_inputs(root: &Path) -> Inputs<'_> {
        Inputs {
            control: root,
            version: env!("CARGO_PKG_VERSION"),
            projects: vec![root.to_path_buf()],
            user: false,
        }
    }

    /// One endpoint answer serves a whole repair or removal. A service that was
    /// replaced in between cannot supply a second one.
    #[test]
    fn repair_and_removal_ask_the_service_once() {
        use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
        use std::{sync::mpsc, time::Duration};
        const WAIT: Duration = Duration::from_secs(60);

        if !airk_ipc::test_support::enter_isolated_git_test() {
            return;
        }
        let owner = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let control = owner.path().canonicalize().unwrap().join("control");
        prepare_root(&control).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (sender, requests) = mpsc::channel();
        let address = endpoint(&control, "control").unwrap();
        let mut listener = runtime.block_on(async { Listener::bind(&address).unwrap() });
        runtime.spawn(async move {
            loop {
                let mut stream = listener.accept().await.unwrap();
                let request: airk_core::service::ControlRequest =
                    read_message(&mut stream, WAIT).await.unwrap().unwrap();
                sender
                    .send(serde_json::to_value(&request.method).unwrap())
                    .unwrap();
                let answer = json!({"status": "agent_refused", "message": "fixture"});
                write_message(&mut stream, &answer, WAIT).await.unwrap();
            }
        });
        let asked = || requests.try_iter().collect::<Vec<Value>>();
        let once = [json!({"agent_endpoint": {}})];

        let fixture = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let file = fixture.path().join(".mcp.json");
        fs::write(&file, ORIGINAL).unwrap();
        let inputs = Inputs {
            control: &control,
            ..removal_inputs(fixture.path())
        };
        let error = repair(&inputs, None).unwrap_err();
        assert_eq!(
            error.message,
            "the AIRK service's HTTPS endpoint is not available"
        );
        assert_eq!(asked(), once);
        let entries = report(&inputs).entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(asked(), once);
        // The selected entry is checked again just before its edit.
        let result = remove(&inputs, None, &entries).unwrap();
        assert_eq!(result["actions"][0]["changed"], true, "{result}");
        assert_eq!(asked(), once);
    }

    /// Another program saves while AIRK writes. Its version stands, and the
    /// action says that nothing was changed.
    #[test]
    fn a_removal_never_overwrites_a_save_of_another_program() {
        let fixture = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let file = fixture.path().join(".mcp.json");
        fs::write(&file, ORIGINAL).unwrap();
        let result = config::with_before_publish(
            |path| fs::write(path, CONCURRENT).unwrap(),
            || remove(&removal_inputs(fixture.path()), None, &[]),
        )
        .unwrap();
        let action = &result["actions"][0];
        assert_eq!(action["changed"], Value::Null, "{result}");
        assert!(
            action["error"]
                .as_str()
                .unwrap()
                .starts_with("Another program changed "),
            "{result}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), CONCURRENT);
        assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 1);
    }
}

#[cfg(test)]
mod hook_transaction_tests {
    use super::{UserEnv, checked_hook_source, config::hooks::HookFlavor, hook_file};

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
        let home = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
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
        let codex_file = home.path().join(".codex").join("hooks.json");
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
            assert!(row.get("recovery").is_none());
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

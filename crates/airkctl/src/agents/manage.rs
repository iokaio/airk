// SPDX-License-Identifier: Apache-2.0
//! Configuration reports for MCP status and removal of predecessor hooks.
use super::config::{self, Observations, Platform, UserEnv};
use crate::contract::{ErrorLine, ExitClass};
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
        .map_err(edit_failed)?
    } else {
        false
    };
    Ok(json!({"schema": 1, "client": name, "file": file, "action": "remove", "changed": changed}))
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

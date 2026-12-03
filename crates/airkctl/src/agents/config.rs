// SPDX-License-Identifier: Apache-2.0
//! Agent MCP configuration (split plan §6.4, §8.4; U12, U49, U91, U92): the
//! one native implementation of `airk agents list/connect/repair/remove`.
//!
//! The TypeScript in `packages/vscode/src` (`agentConfigHealth.ts`,
//! `agentConfig.ts`, `agentToml.ts`, `unifiedAgentConfig.ts`, `model.ts`,
//! `serviceHttp.ts`, `globalAgentInventory.ts`) is the semantic reference.
//! The split narrows it: pre-split migration, clean-break cleanup plans,
//! reconnect ledgers and stdio rebinding are not ported (§9.3 owns pre-split
//! cleanup). U110 supersedes the U92 helper: `connect` writes only the
//! endpoint URL and the `X-AIRK-Response-Mode` header, entries are recognized
//! by URL, and legacy credential fields are reported and repaired away.
//!
//! Classification and edits are pure functions over file text and injected
//! observations; `io`, retention and its eligibility/native adapters own the
//! invoking-user file-system boundary.
//! Unknown observations are never reported as `ok` or as foreignness.
use serde::Serialize;
use std::path::PathBuf;

mod classify;
mod edit;
mod edit_record;
mod eligibility;
pub(crate) mod hooks;
mod io;
mod jsonc;
mod locations;
mod recognize;
mod retention;
pub(in crate::agents) use retention::exchange_retaining_original;
#[cfg(test)]
mod tests;
mod toml;
#[cfg(test)]
mod writer_test_support;
#[cfg(test)]
pub(crate) use writer_test_support::Editable as EditableFixture;

pub(crate) use crate::contract::{Agent, Class, Entry, Scope, Transport};
pub(crate) use classify::{Classifier, FileReport, revalidate_entry};
#[cfg(test)]
pub(crate) use edit::connect;
pub(crate) use edit::{Target, codex_timeout_short, connect_scoped, remove, repair};
pub(crate) use edit_record::Operation as EditOperation;
#[cfg(test)]
pub(crate) use io::edit_file;
pub(crate) use io::{edit_file_for, expand_user_files, path_exists, preflight_edit, read_config};
pub(crate) use locations::{PROJECT_FILES, Platform, UserEnv, user_locations};
pub(crate) use retention::{EditFailure, EditFailureKind};

/// Codex's `tool_timeout_sec` for an AIRK entry. Codex cuts a tool call off
/// after 60 s by default; Answer runs to 600 s plus 5 s for delivery
/// (airk-core `read_attempt::MAX_ANSWER_READ_BUDGET`), so every connected or
/// repaired Codex entry asks for at least that.
pub(crate) const CODEX_TOOL_TIMEOUT_SEC: u64 =
    airk_core::read_attempt::MAX_ANSWER_READ_BUDGET.as_secs();

impl Agent {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Agent::Codex => "codex",
            Agent::Claude => "claude",
            Agent::Copilot => "copilot",
            Agent::Gemini => "gemini",
            Agent::Antigravity => "antigravity",
            Agent::Cursor => "cursor",
            Agent::Roo => "roo",
            Agent::Junie => "junie",
        }
    }

    /// `AGENT_CONFIG_LABELS` in `agentConfigHealth.ts`.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Copilot => "VS Code / GitHub Copilot Chat",
            Agent::Gemini => "Gemini CLI",
            Agent::Antigravity => "Google Antigravity",
            Agent::Cursor => "Cursor",
            Agent::Roo => "Roo Code",
            Agent::Junie => "JetBrains Junie",
        }
    }

    /// The project-level server container.
    pub(crate) fn container(self) -> &'static str {
        match self {
            Agent::Codex => "mcp_servers",
            Agent::Copilot => "servers",
            _ => "mcpServers",
        }
    }

    /// Whether `connect` and `repair` may write this agent's files (U91).
    pub(crate) fn connectable(self) -> bool {
        matches!(self, Agent::Claude | Agent::Codex | Agent::Copilot)
    }
}

/// `AgentConfigFinding` (explorerContracts.ts), field for field, so the
/// extension renders it unchanged. `containerPath` appears only when it is
/// not the single top-level container.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Finding {
    pub(crate) agent: Agent,
    pub(crate) label: &'static str,
    pub(crate) file: String,
    pub(crate) scope: Scope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) server_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) container_path: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) connection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) collection: Option<String>,
    pub(crate) problem: Class,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) detail: Option<String>,
}

impl Finding {
    pub(crate) fn unreadable(agent: Agent, scope: Scope, file: &str, detail: String) -> Self {
        Finding {
            agent,
            label: agent.label(),
            file: file.to_string(),
            scope,
            server_key: None,
            container_path: None,
            command: None,
            url: None,
            connection_id: None,
            root: None,
            collection: None,
            problem: Class::Unreadable,
            detail: Some(detail),
        }
    }
}

/// Everything classification needs from outside the file text.
pub(crate) struct Observations<'a> {
    /// The URL the running service publishes, when known.
    pub(crate) endpoint_url: Option<&'a str>,
    /// `Some(false)` only for an observed absence; `None` when unknown.
    pub(crate) path_exists: &'a dyn Fn(&str) -> Option<bool>,
    /// Executables proven to belong to an AIRK installation of this user;
    /// the only proof for a user-level stdio entry.
    pub(crate) verified_launchers: &'a [String],
    /// Compare paths case-insensitively with either separator.
    pub(crate) windows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Blocker {
    pub(crate) code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<String>,
}

/// `airk agents list`: files checked, findings (non-`ok`), every
/// recognized entry (`status: null` when an observation was unavailable) and
/// inventory blockers.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    pub(crate) checked: Vec<String>,
    pub(crate) findings: Vec<Finding>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) blockers: Vec<Blocker>,
}

impl Report {
    fn add(&mut self, file: String, report: Option<FileReport>) {
        let Some(report) = report else { return };
        if report.checked {
            self.checked.push(file);
        }
        self.findings.extend(report.findings);
        self.entries.extend(report.entries);
    }
}

const REDIRECTED: &str =
    "The configuration folder is a link or resolves outside this project, so it was not checked.";

/// Read and classify every recognized project file under `project_roots`
/// and the given user-level files. Read-only; missing files are skipped.
pub(crate) fn list(
    project_roots: &[PathBuf],
    user_files: &[(Agent, PathBuf)],
    observations: &Observations<'_>,
) -> Report {
    let mut report = Report::default();
    let mut classifier = Classifier::new(observations);
    for root in project_roots {
        for (agent, parts) in PROJECT_FILES {
            let file = parts
                .iter()
                .fold(root.clone(), |path, part| path.join(part));
            let shown = file.display().to_string();
            let source = match io::folder_state(root, &parts[..parts.len() - 1]) {
                Ok(io::FolderState::Absent) => continue,
                Ok(io::FolderState::Redirected) => Err(REDIRECTED.to_string()),
                Ok(io::FolderState::Present) => io::read_config(&file),
                Err(error) => Err(error),
            };
            let found = classifier.read(agent, Scope::Project, &shown, source);
            report.add(shown, found);
        }
    }
    for (agent, file) in user_files {
        let shown = file.display().to_string();
        let source = match file.parent().map(io::direct_directory) {
            Some(Ok(true)) => io::read_config(file),
            Some(Ok(false)) => continue,
            Some(Err(error)) => Err(error),
            None => Err("configuration file has no parent folder".to_string()),
        };
        let found = classifier.read(*agent, Scope::User, &shown, source);
        report.add(shown, found);
    }
    report
}

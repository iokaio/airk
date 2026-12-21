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
//! endpoint URL and the configured scope, entries are recognized
//! by URL, and legacy credential fields are reported and repaired away.
//!
//! Classification and edits are pure functions over file text and injected
//! observations. `io` and `writer` own the file system, and `setup` owns the
//! reviewed change that a user asks for.
//! Unknown observations are never reported as `ok` or as foreignness.
use serde::Serialize;
use std::path::PathBuf;

pub mod check;
mod classify;
mod edit;
pub mod hooks;
mod io;
mod jsonc;
mod locations;
mod native;
mod outside;
mod recognize;
pub mod setup;
#[cfg(test)]
mod tests;
mod toml;
mod writer;
#[cfg(any(test, feature = "test-support"))]
pub use io::with_before_publish;

pub use airk_core::agent_clients::{Agent, Class, Entry, Scope, Transport};
pub use classify::{Classifier, FileReport, revalidate_entry};
#[cfg(test)]
pub use edit::connect;
pub use edit::{Target, codex_timeout_short, connect_scoped, remove, repair};
pub use io::{edit_file, expand_user_files, path_exists, preflight_edit, read_config};
pub use locations::{PROJECT_FILES, Platform, UserEnv, user_locations};
pub use writer::{EditFailure, EditFailureKind};

/// Use the general read allowance of 125 seconds, including delivery.
pub const CODEX_TOOL_TIMEOUT_SEC: u64 = airk_core::read_attempt::MAX_READ_BUDGET.as_secs();

/// `AgentConfigFinding` (explorerContracts.ts), field for field, so the
/// extension renders it unchanged. `containerPath` appears only when it is
/// not the single top-level container.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub agent: Agent,
    pub label: &'static str,
    pub file: String,
    pub scope: Scope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container_path: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    pub problem: Class,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Finding {
    pub fn unreadable(agent: Agent, scope: Scope, file: &str, detail: String) -> Self {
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
pub struct Observations<'a> {
    /// The URL the running service publishes, when known.
    pub endpoint_url: Option<&'a str>,
    /// `Some(false)` only for an observed absence; `None` when unknown.
    pub path_exists: &'a dyn Fn(&str) -> Option<bool>,
    /// Executables proven to belong to an AIRK installation of this user;
    /// the only proof for a user-level stdio entry.
    pub verified_launchers: &'a [String],
    /// Compare paths case-insensitively with either separator.
    pub windows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Blocker {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// `airk agents list`: files checked, findings (non-`ok`), every
/// recognized entry (`status: null` when an observation was unavailable) and
/// inventory blockers.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub checked: Vec<String>,
    pub findings: Vec<Finding>,
    pub entries: Vec<Entry>,
    pub blockers: Vec<Blocker>,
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

/// Read and classify every recognized project file under `project_roots`
/// and the given user-level files. Read-only; missing files are skipped.
pub fn list(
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
            let found = classifier.read(agent, Scope::Project, &shown, io::read_config(&file));
            report.add(shown, found);
        }
    }
    for (agent, file) in user_files {
        let shown = file.display().to_string();
        let found = classifier.read(*agent, Scope::User, &shown, io::read_config(file));
        report.add(shown, found);
    }
    report
}

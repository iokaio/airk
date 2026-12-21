// SPDX-License-Identifier: Apache-2.0
//! Reviewed changes of AIRK's own entry in a client's settings file: requests,
//! reviews and results. The operation itself is
//! `airk_ipc::agent_clients::setup`; its contract is beside it.
//!
//! No text here comes from another entry of the file.
use super::Scope;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The clients in whose settings AIRK writes its entry. They have the names
/// that `airk skills` uses.
pub use crate::personal_skills::SkillClient as Client;

/// What an answer says about a client that AIRK did not see working.
pub const NOT_OBSERVED: &str =
    "AIRK did not see the client use this. Start a new session in the client to check.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClientAction {
    Connect,
    Disconnect,
}

/// Why this file and no other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileChosenBy {
    /// The client's documented place.
    Default,
    CodexHome,
    ClaudeConfigDir,
    CopilotHome,
    VscodePortable,
    /// The project folder that the user named.
    ProjectFolder,
}

impl FileChosenBy {
    /// The environment variable that moved the file.
    pub const fn variable(self) -> Option<&'static str> {
        match self {
            Self::Default | Self::ProjectFolder => None,
            Self::CodexHome => Some("CODEX_HOME"),
            Self::ClaudeConfigDir => Some("CLAUDE_CONFIG_DIR"),
            Self::CopilotHome => Some("COPILOT_HOME"),
            Self::VscodePortable => Some("VSCODE_PORTABLE"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    Folder,
    Group,
}

/// Where the client starts to search. It gives no access.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefaultLocation {
    pub kind: LocationKind,
    /// The stable ID, so that a later rename does not disconnect the client.
    pub id: String,
    pub name: String,
    /// The folders that it covers, and how many of them agents may read.
    pub folders: u32,
    pub available: u32,
}

/// What an apply writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryChange {
    Add,
    Update,
    Remove,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SetupWarning {
    /// Agents may not read every folder of the default search location.
    DefaultPartial,
    /// The entry is turned off in the client. AIRK leaves that choice alone.
    EntryDisabled,
}

/// An entry of AIRK that this change leaves as it is.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OtherEntry {
    pub file: String,
    pub container_path: Vec<String>,
    pub server_key: String,
}

/// One change, before or after it was made.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct ClientChange {
    pub action: ClientAction,
    pub client: Client,
    pub scope: Scope,
    /// The resolved project folder, when the caller named one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_folder: Option<String>,
    pub file: String,
    pub file_exists: bool,
    pub chosen_by: FileChosenBy,
    /// Null when the change covers several entries or none.
    pub server_key: Option<String>,
    /// Null for a disconnect.
    pub url: Option<String>,
    pub default: Option<DefaultLocation>,
    pub change: EntryChange,
    /// AIRK's entries as they are, without the values of fields that AIRK
    /// does not write.
    pub before: Option<String>,
    pub after: Option<String>,
    pub warnings: Vec<SetupWarning>,
    pub other_entries: Vec<OtherEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct ClientReview {
    /// Send it with the same request to make this change.
    pub request_id: String,
    pub expires_at_unix_ms: u64,
    #[serde(flatten)]
    pub change: ClientChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct ClientResult {
    #[serde(flatten)]
    pub change: ClientChange,
    /// Whether the file is different now.
    pub changed: bool,
    pub note: String,
}

/// Exact text and its place, for a person who edits the file by hand.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    pub client: Client,
    pub scope: Scope,
    pub file: String,
    pub chosen_by: FileChosenBy,
    /// `json` or `toml`.
    pub format: String,
    pub text: String,
    /// The client's own command for the same entry, where it has one.
    pub command: Option<String>,
    pub note: String,
}

/// Why nothing was done, or that the outcome is not known. The code is
/// stable, the message is not.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetupRefusal {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl SetupRefusal {
    pub const OUTCOME_UNKNOWN: &str = "client_edit_outcome_unknown";

    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(mut self) -> Self {
        self.retryable = true;
        self
    }

    /// The request itself can never mean anything.
    pub fn is_usage(&self) -> bool {
        matches!(
            self.code.as_str(),
            "invalid_request_id" | "client_project_unsupported"
        )
    }

    /// The change may have been made.
    pub fn is_unknown(&self) -> bool {
        self.code == Self::OUTCOME_UNKNOWN
    }

    /// The user can still add or remove the entry by hand.
    pub fn by_hand(&self) -> bool {
        matches!(
            self.code.as_str(),
            "client_file_unreadable"
                | "client_folder_missing"
                | "client_entry_ambiguous"
                | "client_entry_foreign"
                | "client_entry_unsupported"
                | "client_edit_refused"
                | "client_file_changed"
        )
    }
}

impl fmt::Display for SetupRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SetupRefusal {}

// SPDX-License-Identifier: Apache-2.0
//! The entries of AIRK in agent settings files, with strict decode and schema
//! rules. `airk_ipc::agent_clients` reads and edits the files.
pub mod admin;
pub mod check;
pub mod setup;

use crate::identity::Incarnation;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize};

/// The agents whose files AIRK reads. `copilot` is VS Code, a name from before
/// AIRK knew the Copilot CLI (`copilot_cli`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Claude,
    Copilot,
    #[serde(rename = "copilot_cli")]
    CopilotCli,
    Grok,
    Gemini,
    Antigravity,
    Cursor,
    Roo,
    Junie,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Project,
    User,
}

/// The §6.4 classes, plus `unreadable` for a present file that could not be
/// read or parsed (it could hide a broken entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    StdioRetired,
    StdioMissingCommand,
    HttpsUnknownConnection,
    HttpsEndpointMismatch,
    HttpsHelperMissing,
    Ok,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Stdio,
    Https,
}

/// One recognized entry, healthy ones included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub agent: Agent,
    pub scope: Scope,
    pub file: String,
    /// Exact declaration container, carried unchanged from the native report.
    pub container_path: Vec<String>,
    /// A proven helper or launcher can establish ownership with a custom key.
    pub server_key: String,
    pub transport: Transport,
    /// `None`: recognized, but an observation it needs is unavailable.
    #[serde(deserialize_with = "entry_status")]
    #[schemars(schema_with = "entry_status_schema", required)]
    pub status: Option<Class>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "entry_connection_schema")]
    pub connection_id: Option<Incarnation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
}

// Unlike optional observation fields, the report always emits status, including null.
fn entry_status<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Class>, D::Error> {
    Option::<Class>::deserialize(deserializer)
}

fn entry_status_schema(generator: &mut SchemaGenerator) -> Schema {
    json_schema!({"anyOf": [generator.subschema_for::<Class>(), {"type": "null"}]})
}

fn entry_connection_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"anyOf": [{"type": "string", "pattern": "^[0-9a-f]{32}$"}, {"type": "null"}]})
}

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Agent::Codex => "codex",
            Agent::Claude => "claude",
            Agent::Copilot => "copilot",
            Agent::CopilotCli => "copilot_cli",
            Agent::Grok => "grok",
            Agent::Gemini => "gemini",
            Agent::Antigravity => "antigravity",
            Agent::Cursor => "cursor",
            Agent::Roo => "roo",
            Agent::Junie => "junie",
        }
    }

    /// `AGENT_CONFIG_LABELS` in `agentConfigHealth.ts`.
    pub fn label(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Copilot => "VS Code / GitHub Copilot Chat",
            Agent::CopilotCli => "Copilot CLI",
            Agent::Grok => "Grok CLI",
            Agent::Gemini => "Gemini CLI",
            Agent::Antigravity => "Google Antigravity",
            Agent::Cursor => "Cursor",
            Agent::Roo => "Roo Code",
            Agent::Junie => "JetBrains Junie",
        }
    }

    /// The project-level server container.
    pub fn container(self) -> &'static str {
        match self {
            Agent::Codex | Agent::Grok => "mcp_servers",
            Agent::Copilot => "servers",
            _ => "mcpServers",
        }
    }

    /// Whether AIRK writes its entry in this agent's files. It only recognizes
    /// the entries of the others.
    pub fn connectable(self) -> bool {
        matches!(
            self,
            Agent::Codex
                | Agent::Claude
                | Agent::Copilot
                | Agent::CopilotCli
                | Agent::Grok
                | Agent::Antigravity
        )
    }
}

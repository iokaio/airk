// SPDX-License-Identifier: Apache-2.0
//! Agent names and installation capabilities.

use crate::agent_assist::hook::HookClient;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentId {
    Claude,
    Copilot,
    Grok,
    Agy,
    Codex,
    Gemini,
    Cursor,
    Roo,
    Junie,
}

impl AgentId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Copilot => "copilot",
            Self::Grok => "grok",
            Self::Agy => "agy",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::Cursor => "cursor",
            Self::Roo => "roo",
            Self::Junie => "junie",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectClient {
    Claude,
    Codex,
    Vscode,
}

pub struct AgentDefinition {
    pub id: AgentId,
    pub display_name: &'static str,
    pub aliases: &'static [&'static str],
    pub connect_client: Option<ConnectClient>,
    pub hook_client: Option<HookClient>,
    pub manage_skills: bool,
}

impl AgentDefinition {
    fn row(&self) -> AgentCatalogRow {
        AgentCatalogRow {
            id: self.id,
            display_name: self.display_name.into(),
            aliases: self.aliases.iter().map(|&alias| alias.into()).collect(),
            manage_skills: self.manage_skills,
            connect_client: self.connect_client,
            hook_client: self.hook_client,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentCatalogRow {
    pub id: AgentId,
    pub display_name: String,
    pub aliases: Vec<String>,
    pub manage_skills: bool,
    pub connect_client: Option<ConnectClient>,
    pub hook_client: Option<HookClient>,
}

fn rows() -> Vec<AgentCatalogRow> {
    AGENTS.iter().map(AgentDefinition::row).collect()
}

pub fn definition(id: &str) -> Option<&'static AgentDefinition> {
    AGENTS.iter().find(|agent| agent.id.as_str() == id)
}

const fn setup_only(id: AgentId, display_name: &'static str) -> AgentDefinition {
    AgentDefinition {
        id,
        display_name,
        aliases: &[],
        connect_client: None,
        hook_client: None,
        manage_skills: false,
    }
}

pub const AGENTS: &[AgentDefinition] = &[
    AgentDefinition {
        id: AgentId::Claude,
        display_name: "Claude Code",
        aliases: &["claude-code", "claude_code"],
        connect_client: Some(ConnectClient::Claude),
        hook_client: Some(HookClient::ClaudeCode),
        manage_skills: true,
    },
    AgentDefinition {
        id: AgentId::Copilot,
        display_name: "GitHub Copilot",
        aliases: &["vscode"],
        connect_client: Some(ConnectClient::Vscode),
        hook_client: Some(HookClient::Copilot),
        manage_skills: true,
    },
    AgentDefinition {
        manage_skills: true,
        ..setup_only(AgentId::Grok, "Grok")
    },
    AgentDefinition {
        aliases: &["antigravity"],
        manage_skills: true,
        ..setup_only(AgentId::Agy, "Google Antigravity")
    },
    AgentDefinition {
        id: AgentId::Codex,
        display_name: "Codex",
        aliases: &[],
        connect_client: Some(ConnectClient::Codex),
        hook_client: Some(HookClient::Codex),
        manage_skills: true,
    },
    AgentDefinition {
        manage_skills: true,
        ..setup_only(AgentId::Gemini, "Gemini CLI")
    },
    setup_only(AgentId::Cursor, "Cursor"),
    setup_only(AgentId::Roo, "Roo Code"),
    setup_only(AgentId::Junie, "JetBrains Junie"),
];

/// Every platform's rows for static clients, independent of the generator host.
pub fn static_catalog() -> std::collections::BTreeMap<&'static str, Vec<AgentCatalogRow>> {
    ["windows", "linux", "macos"]
        .into_iter()
        .map(|name| (name, rows()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn static_and_live_catalogs_match_handwritten_cases_on_every_platform() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/split/i3/agent_inventory_cases.json"
        ))
        .unwrap();
        let catalogs = static_catalog();
        for platform in ["windows", "linux", "macos"] {
            assert_eq!(serde_json::to_value(&catalogs[platform]).unwrap(), fixture);
        }
        assert_eq!(serde_json::to_value(rows()).unwrap(), fixture);
    }

    #[test]
    fn hook_clients_keep_their_serialized_names() {
        assert_eq!(
            serde_json::to_string(&HookClient::ClaudeCode).unwrap(),
            r#""claude-code""#
        );
        assert_eq!(
            serde_json::to_string(&HookClient::Codex).unwrap(),
            r#""codex""#
        );
        assert_eq!(
            serde_json::to_string(&HookClient::Copilot).unwrap(),
            r#""copilot""#
        );
    }
}

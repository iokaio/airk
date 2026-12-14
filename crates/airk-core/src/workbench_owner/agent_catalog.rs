// SPDX-License-Identifier: Apache-2.0
//! Agent names, capabilities and Workbench adapter admission.

use crate::{agent_assist::hook::HookClient, workbench_admission::EditMode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentPlatform {
    Windows,
    Linux,
    Macos,
    Other,
}

impl AgentPlatform {
    pub fn current() -> Self {
        match std::env::consts::OS {
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            "macos" => Self::Macos,
            _ => Self::Other,
        }
    }
}

/// Modes enforced by the adapter for the selected platform.
pub fn admitted_modes(id: &str, platform: AgentPlatform) -> &'static [EditMode] {
    use EditMode::{AskBeforeEditing, Automatic, FullAccess, ReadOnly};

    match (id, platform) {
        ("claude" | "codex", _) => &[FullAccess, Automatic, AskBeforeEditing, ReadOnly],
        ("copilot", _) => &[FullAccess, AskBeforeEditing, ReadOnly],
        ("grok" | "agy", AgentPlatform::Windows) => &[FullAccess],
        _ => &[],
    }
}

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
    pub executable_candidates: &'static [&'static str],
    pub connect_client: Option<ConnectClient>,
    pub hook_client: Option<HookClient>,
    pub sign_in_command: Option<&'static str>,
    /// Arguments for the native observation only. Never serialize them.
    pub sign_in_check_args: Option<&'static [&'static str]>,
    pub manage_permissions: bool,
    pub manage_skills: bool,
}

impl AgentDefinition {
    fn row(&self, platform: AgentPlatform) -> AgentCatalogRow {
        let workbench_modes = admitted_modes(self.id.as_str(), platform).to_vec();
        let launch_workbench = !workbench_modes.is_empty();
        let workbench_unavailable_reason = (!launch_workbench).then(|| {
            match self.id {
                AgentId::Gemini => {
                    "Workbench does not support starting Gemini CLI. Use Google Antigravity (agy)."
                }
                _ => "Workbench cannot start this agent.",
            }
            .into()
        });
        AgentCatalogRow {
            id: self.id,
            display_name: self.display_name.into(),
            aliases: self.aliases.iter().map(|&alias| alias.into()).collect(),
            executable_candidates: self
                .executable_candidates
                .iter()
                .map(|&name| name.into())
                .collect(),
            detect_installed: !self.executable_candidates.is_empty(),
            launch_workbench,
            manage_permissions: self.manage_permissions,
            manage_skills: self.manage_skills,
            connect_client: self.connect_client,
            hook_client: self.hook_client,
            sign_in_command: self.sign_in_command.map(Into::into),
            sign_in_check: self.sign_in_check_args.is_some(),
            workbench_modes,
            workbench_unavailable_reason,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentCatalogRow {
    pub id: AgentId,
    pub display_name: String,
    pub aliases: Vec<String>,
    pub executable_candidates: Vec<String>,
    pub detect_installed: bool,
    pub launch_workbench: bool,
    pub manage_permissions: bool,
    pub manage_skills: bool,
    pub connect_client: Option<ConnectClient>,
    pub hook_client: Option<HookClient>,
    pub sign_in_command: Option<String>,
    pub sign_in_check: bool,
    pub workbench_modes: Vec<EditMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbench_unavailable_reason: Option<String>,
}

pub fn rows(platform: AgentPlatform) -> Vec<AgentCatalogRow> {
    AGENTS.iter().map(|agent| agent.row(platform)).collect()
}

pub fn definition(id: &str) -> Option<&'static AgentDefinition> {
    AGENTS.iter().find(|agent| agent.id.as_str() == id)
}

pub fn discoverable() -> impl Iterator<Item = &'static AgentDefinition> {
    AGENTS
        .iter()
        .filter(|agent| !agent.executable_candidates.is_empty())
}

/// Registered picker adapters, including those unavailable on this host.
pub fn workbench_adapters() -> impl Iterator<Item = &'static str> {
    use AgentPlatform::{Linux, Macos, Windows};
    AGENTS.iter().map(|agent| agent.id.as_str()).filter(|id| {
        [Windows, Linux, Macos]
            .into_iter()
            .any(|platform| !admitted_modes(id, platform).is_empty())
    })
}

const fn setup_only(id: AgentId, display_name: &'static str) -> AgentDefinition {
    AgentDefinition {
        id,
        display_name,
        aliases: &[],
        executable_candidates: &[],
        connect_client: None,
        hook_client: None,
        sign_in_command: None,
        sign_in_check_args: None,
        manage_permissions: false,
        manage_skills: false,
    }
}

pub const AGENTS: &[AgentDefinition] = &[
    AgentDefinition {
        id: AgentId::Claude,
        display_name: "Claude Code",
        aliases: &["claude-code", "claude_code"],
        executable_candidates: &["claude"],
        connect_client: Some(ConnectClient::Claude),
        hook_client: Some(HookClient::ClaudeCode),
        sign_in_command: Some("claude auth login"),
        sign_in_check_args: Some(&["--safe-mode", "auth", "status", "--json"]),
        manage_permissions: true,
        manage_skills: true,
    },
    AgentDefinition {
        id: AgentId::Copilot,
        display_name: "GitHub Copilot",
        aliases: &["vscode"],
        executable_candidates: &["copilot"],
        connect_client: Some(ConnectClient::Vscode),
        hook_client: Some(HookClient::Copilot),
        sign_in_command: Some("copilot login"),
        sign_in_check_args: None,
        manage_permissions: true,
        manage_skills: true,
    },
    AgentDefinition {
        executable_candidates: &["grok"],
        sign_in_command: Some("grok login"),
        manage_permissions: true,
        manage_skills: true,
        ..setup_only(AgentId::Grok, "Grok")
    },
    AgentDefinition {
        aliases: &["antigravity"],
        executable_candidates: &["agy"],
        sign_in_command: Some("agy acp --login"),
        manage_permissions: true,
        manage_skills: true,
        ..setup_only(AgentId::Agy, "Google Antigravity")
    },
    AgentDefinition {
        id: AgentId::Codex,
        display_name: "Codex",
        aliases: &[],
        executable_candidates: &["codex"],
        connect_client: Some(ConnectClient::Codex),
        hook_client: Some(HookClient::Codex),
        sign_in_command: Some("codex login"),
        sign_in_check_args: Some(&["login", "status"]),
        manage_permissions: true,
        manage_skills: true,
    },
    AgentDefinition {
        executable_candidates: &["gemini"],
        manage_permissions: true,
        manage_skills: true,
        ..setup_only(AgentId::Gemini, "Gemini CLI")
    },
    setup_only(AgentId::Cursor, "Cursor"),
    setup_only(AgentId::Roo, "Roo Code"),
    setup_only(AgentId::Junie, "JetBrains Junie"),
];

/// Every platform's rows for static clients, independent of the generator host.
pub fn static_catalog() -> std::collections::BTreeMap<&'static str, Vec<AgentCatalogRow>> {
    [
        ("windows", AgentPlatform::Windows),
        ("linux", AgentPlatform::Linux),
        ("macos", AgentPlatform::Macos),
    ]
    .into_iter()
    .map(|(name, platform)| (name, rows(platform)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn static_and_live_catalogs_match_handwritten_cases_on_every_platform() {
        let fixture: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../fixtures/split/i3/agent_inventory_cases.json"
        ))
        .unwrap();
        let static_rows = static_catalog();
        let flags = [
            (
                "windows",
                [true, true, true, true, true, false, false, false, false],
            ),
            (
                "linux",
                [true, true, false, false, true, false, false, false, false],
            ),
            (
                "macos",
                [true, true, false, false, true, false, false, false, false],
            ),
        ];
        for ((name, platform), (_, launch_flags)) in [
            ("windows", AgentPlatform::Windows),
            ("linux", AgentPlatform::Linux),
            ("macos", AgentPlatform::Macos),
        ]
        .into_iter()
        .zip(flags)
        {
            let mut expected = fixture.clone();
            for (row, launch) in expected.iter_mut().zip(launch_flags) {
                let modes = row["modes"][name].clone();
                row.as_object_mut().unwrap().remove("modes").unwrap();
                row["workbench_modes"] = modes;
                row["launch_workbench"] = launch.into();
                if !launch && row.get("workbench_unavailable_reason").is_none() {
                    row["workbench_unavailable_reason"] =
                        "Workbench cannot start this agent.".into();
                }
            }
            assert_eq!(
                serde_json::to_value(rows(platform)).unwrap(),
                Value::from(expected)
            );
            assert_eq!(rows(platform), static_rows[name]);
        }
    }

    #[test]
    fn workbench_omission_reasons_are_specific_or_generic_and_absent_when_supported() {
        for platform in [
            AgentPlatform::Windows,
            AgentPlatform::Linux,
            AgentPlatform::Macos,
        ] {
            let catalog = rows(platform);
            let row = |id| {
                catalog
                    .iter()
                    .find(|row| row.id.as_str() == id)
                    .expect("all checked IDs have catalog rows")
            };

            assert!(!row("cursor").launch_workbench);
            assert_eq!(
                row("cursor").workbench_unavailable_reason.as_deref(),
                Some("Workbench cannot start this agent.")
            );
            assert!(!row("gemini").launch_workbench);
            assert_eq!(
                row("gemini").workbench_unavailable_reason.as_deref(),
                Some(
                    "Workbench does not support starting Gemini CLI. Use Google Antigravity (agy)."
                )
            );
            assert!(row("codex").launch_workbench);
            assert_eq!(row("codex").workbench_unavailable_reason, None);
        }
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

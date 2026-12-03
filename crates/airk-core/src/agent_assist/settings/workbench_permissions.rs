// SPDX-License-Identifier: Apache-2.0
//! Decisions 53–55. Operator preferences are independent of the adapter's admitted modes.
use super::{SettingChange, SettingsApply, SettingsDocument};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const FULL_ACCESS_WARNING: &str =
    "Full access lets the agent edit files and run commands without asking.";
pub const FULL_ACCESS_ACK: &str = "workbench.permissions.fullAccessAcknowledgedV1";
pub(super) const LEVELS: &[&str] = &["inherit", "full_access", "automatic", "ask_before_editing"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    FullAccess,
    Automatic,
    AskBeforeEditing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AgentCli {
    Claude,
    Codex,
    Copilot,
    Grok,
    Agy,
    Gemini,
}

impl std::str::FromStr for AgentCli {
    type Err = &'static str;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::parse_id(id).ok_or("Choose claude, codex, copilot, grok, agy or gemini.")
    }
}

impl AgentCli {
    pub const ALL: [Self; 6] = [
        Self::Claude,
        Self::Codex,
        Self::Copilot,
        Self::Grok,
        Self::Agy,
        Self::Gemini,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
            Self::Grok => "grok",
            Self::Agy => "agy",
            Self::Gemini => "gemini",
        }
    }

    pub fn parse_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.id() == id)
    }

    pub fn setting_key(self) -> &'static str {
        match self {
            Self::Claude => "workbench.permissions.claude",
            Self::Codex => "workbench.permissions.codex",
            Self::Copilot => "workbench.permissions.copilot",
            Self::Grok => "workbench.permissions.grok",
            Self::Agy => "workbench.permissions.agy",
            Self::Gemini => "workbench.permissions.gemini",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PermissionSource {
    Factory,
    Saved,
    Draft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestedPermission {
    pub level: PermissionLevel,
    pub source: PermissionSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentPermissionPolicy {
    pub agent: AgentCli,
    pub settings_revision: String,
    pub saved_level: Option<PermissionLevel>,
    pub full_access_acknowledged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermissionReview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_token: Option<crate::identity::Incarnation>,
    pub policy: AgentPermissionPolicy,
    pub requested: RequestedPermission,
    pub effective: Option<PermissionLevel>,
    pub acknowledgement_required: bool,
    pub warning: String,
}

impl AgentPermissionPolicy {
    pub fn review(
        &self,
        draft: Option<PermissionLevel>,
        supported: &[PermissionLevel],
    ) -> PermissionReview {
        let requested = self.requested(draft);
        let effective = requested.level.nearest_supported(supported);
        PermissionReview {
            action_token: None,
            policy: self.clone(),
            requested,
            effective,
            acknowledgement_required: effective == Some(PermissionLevel::FullAccess)
                && !self.full_access_acknowledged,
            warning: FULL_ACCESS_WARNING.to_owned(),
        }
    }

    pub fn requested(&self, draft: Option<PermissionLevel>) -> RequestedPermission {
        let (level, source) = match (draft, self.saved_level) {
            (Some(level), _) => (level, PermissionSource::Draft),
            (None, Some(level)) => (level, PermissionSource::Saved),
            (None, None) => (PermissionLevel::FullAccess, PermissionSource::Factory),
        };
        RequestedPermission { level, source }
    }
}

impl PermissionLevel {
    /// An adapter may only fall back towards a stricter qualified editing level.
    /// A read-only client can be offered separately as a read-only activity.
    pub fn nearest_supported(self, supported: &[Self]) -> Option<Self> {
        let ordered: &[Self] = match self {
            Self::FullAccess => &[Self::FullAccess, Self::Automatic, Self::AskBeforeEditing],
            Self::Automatic => &[Self::Automatic, Self::AskBeforeEditing],
            Self::AskBeforeEditing => &[Self::AskBeforeEditing],
        };
        ordered
            .iter()
            .copied()
            .find(|level| supported.contains(level))
    }
}

impl SettingsDocument {
    pub fn agent_permission_policy(
        &self,
        agent: AgentCli,
    ) -> Result<AgentPermissionPolicy, &'static str> {
        const UNAVAILABLE: &str = "workbench_permission_policy_unavailable";
        let key = agent.setting_key();
        if !self.section.is_empty()
            || self.revision.is_empty()
            || self.problems.iter().any(|problem| {
                problem.section.is_empty()
                    && (problem.key.is_empty()
                        || problem.key == key
                        || problem.key == FULL_ACCESS_ACK
                        || problem.key == "workbench.permissions.generation")
            })
        {
            return Err(UNAVAILABLE);
        }
        let global = |key: &str| {
            let mut matches = self.entries.iter().filter(|entry| entry.key == key);
            let entry = matches.next().ok_or(UNAVAILABLE)?;
            if !entry.global_only || matches.next().is_some() {
                return Err(UNAVAILABLE);
            }
            Ok(&entry.value)
        };
        let saved = global(key)?;
        let saved_level = match saved.as_str() {
            Some("inherit") => None,
            _ => Some(serde_json::from_value(saved.clone()).map_err(|_| UNAVAILABLE)?),
        };
        Ok(AgentPermissionPolicy {
            agent,
            settings_revision: self.revision.clone(),
            saved_level,
            full_access_acknowledged: global(FULL_ACCESS_ACK)?.as_bool().ok_or(UNAVAILABLE)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermissionQuery {
    pub agent: AgentCli,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<PermissionLevel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermissionUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_token: Option<crate::identity::Incarnation>,
    pub agent: AgentCli,
    pub expected_revision: String,
    pub change: PermissionChange,
}

/// The helper accepts a closed change and a reviewed settings revision. It cannot
/// turn a browser request into a generic owner-settings write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum PermissionChange {
    Save { level: PermissionLevel },
    Clear,
    AcknowledgeFullAccess,
    RevokeFullAccess,
}

impl PermissionChange {
    pub fn settings_request(self, agent: AgentCli, expected_revision: String) -> SettingsApply {
        let (key, value) = match self {
            Self::Save { level } => (agent.setting_key(), Some(serde_json::json!(level))),
            Self::Clear => (agent.setting_key(), None),
            Self::AcknowledgeFullAccess => (FULL_ACCESS_ACK, Some(Value::Bool(true))),
            Self::RevokeFullAccess => (FULL_ACCESS_ACK, None),
        };
        SettingsApply {
            expected_revision,
            section: String::new(),
            changes: vec![SettingChange {
                key: key.into(),
                value,
            }],
            restore_all: false,
            remove_section: false,
        }
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Operator-visible profile skill inventory and revision-checked actions.
use crate::agent_assist::settings::workbench_permissions::AgentCli;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillAction {
    Install,
    Update,
    Remove,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillStatus {
    Absent,
    Current,
    Outdated,
    LocallyModified,
    Unmanaged,
    Removed,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillChange {
    pub agent: AgentCli,
    pub skill: String,
    pub action: SkillAction,
    pub expected_revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillRow {
    pub skill: String,
    pub activity: String,
    pub topic: String,
    pub release: String,
    pub installed_release: Option<String>,
    pub status: SkillStatus,
    pub revision: String,
    pub actions: Vec<SkillAction>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentSkillInventory {
    pub agent: AgentCli,
    pub executable: Option<String>,
    pub home: String,
    pub readers: Vec<AgentCli>,
    pub skills: Vec<SkillRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillFailure {
    pub code: String,
    pub detail: String,
    pub uncertain: bool,
    pub recovery_locations: Vec<String>,
}

impl SkillFailure {
    pub fn refused(code: &str, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
            uncertain: false,
            recovery_locations: Vec::new(),
        }
    }
}

impl std::fmt::Display for SkillFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)?;
        for path in &self.recovery_locations {
            write!(f, "\n{path}")?;
        }
        Ok(())
    }
}
impl std::error::Error for SkillFailure {}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum SkillMutationResult {
    Inventory(AgentSkillInventory),
    Refused { skill_error: SkillFailure },
}

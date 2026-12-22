// SPDX-License-Identifier: Apache-2.0
//! Signed-in Agent setup inputs and views. The service derives the address and file.
use airk_core::{
    agent_clients::{
        check::ClientStatus,
        setup::{Client, ClientAction, DefaultLocation},
    },
    service_lifecycle::ServiceNeed,
    storage_admin::LoginStartupStatus,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const STATUS: &str = "agents.status";
pub const CONFIG: &str = "agents.config";
pub const TEST: &str = "agents.test";
pub const PREVIEW: &str = "agents.preview";
pub const APPLY: &str = "agents.apply";
pub const STARTUP: &str = "service.startup";
pub const STARTUP_SET: &str = "service.startup_set";

pub const OPERATIONS: [&str; 7] = [STATUS, CONFIG, TEST, PREVIEW, APPLY, STARTUP, STARTUP_SET];

fn default_selection(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "type": ["string", "null"] })
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentSetupStatus {
    pub endpoint: String,
    pub clients: Vec<ClientStatus>,
    pub choices: Vec<DefaultLocation>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentSetupConfig {
    pub client: Client,
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "default_selection")]
    pub default: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentSetupTest {
    pub client: Client,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentSetupPreview {
    pub client: Client,
    pub action: ClientAction,
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "default_selection")]
    pub default: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentSetupApply {
    pub client: Client,
    pub action: ClientAction,
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "default_selection")]
    pub default: Option<String>,
    pub request_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StartupSetting {
    Login,
    KeepRunning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupChange {
    pub setting: StartupSetting,
    pub to: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupRead {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<StartupChange>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupSave {
    pub change: StartupChange,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupReview {
    pub change: StartupChange,
    pub from: bool,
    pub request_id: String,
    pub expires_at_unix_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupStatus {
    pub login: LoginStartupStatus,
    pub keep_running: bool,
    pub explicitly_stopped: bool,
    pub needed_by: Vec<ServiceNeed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<StartupReview>,
}

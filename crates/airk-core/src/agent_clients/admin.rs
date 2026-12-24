// SPDX-License-Identifier: Apache-2.0
//! Agent setup inputs and views shared by the signed-in browser and the owner CLI.
use crate::agent_clients::{
    check::ClientStatus,
    setup::{Client, ClientAction, DefaultLocation, LocationKind},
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

impl AgentSetupStatus {
    pub fn new(
        endpoint: String,
        mut clients: Vec<ClientStatus>,
        choices: Vec<DefaultLocation>,
    ) -> Self {
        for client in &mut clients {
            client.default = client
                .configured_scope
                .as_deref()
                .and_then(|id| choices.iter().find(|place| place.id == id))
                .cloned();
        }
        Self {
            endpoint,
            clients,
            choices,
        }
    }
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

pub fn choices(
    indexes: &[crate::index_catalog::IndexDefinition],
    projects: &[crate::index_catalog::QueryProject],
    memberships: &[crate::group_rules::GroupMember],
    available: impl Fn(&crate::index_catalog::IndexId) -> bool,
) -> Vec<DefaultLocation> {
    let count = |n| u32::try_from(n).unwrap_or(u32::MAX);
    let mut choices = Vec::new();
    for folder in indexes.iter().filter(|folder| !folder.tombstone) {
        choices.push(DefaultLocation {
            kind: LocationKind::Folder,
            id: folder.id.to_string(),
            name: folder.name.clone(),
            folders: 1,
            available: u32::from(available(&folder.id)),
        });
    }
    for group in projects {
        let members: std::collections::BTreeSet<_> = memberships
            .iter()
            .filter(|member| member.project_id == group.id)
            .map(|member| member.index_id)
            .collect();
        choices.push(DefaultLocation {
            kind: LocationKind::Group,
            id: group.id.to_string(),
            name: group.name.clone(),
            folders: count(members.len()),
            available: count(members.iter().filter(|id| available(id)).count()),
        });
    }
    choices
}

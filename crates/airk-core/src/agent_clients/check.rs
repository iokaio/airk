// SPDX-License-Identifier: Apache-2.0
//! What the test of a client's connection found, in five stages. The test
//! itself is `airk_ipc::agent_clients::check`; its contract is beside it.
//!
//! No text here comes from the client's file outside AIRK's own entry, and no
//! text names a folder that agents may not read.
use super::{
    Scope,
    setup::{Client, DefaultLocation, FileChosenBy, LocationKind},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What the test calls itself when it opens a session.
pub const CLIENT: &str = "airk-connection-test";

/// The stages in their order. The first one that does not pass ends the test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// AIRK runs.
    Service,
    /// The client's entry leads to it.
    Endpoint,
    /// Agents may read the default search location.
    Access,
    /// It has an index.
    Index,
    /// A citation of that index opens again.
    Retrieval,
}

impl Stage {
    pub const ALL: [Self; 5] = [
        Self::Service,
        Self::Endpoint,
        Self::Access,
        Self::Index,
        Self::Retrieval,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Service => "Service",
            Self::Endpoint => "Address",
            Self::Access => "Access",
            Self::Index => "Index",
            Self::Retrieval => "Reading",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StageState {
    Passed,
    Failed,
    /// Nothing is known to be wrong, and nothing could be proved.
    NotTestable,
    /// An earlier stage ended the test.
    Skipped,
}

/// The code is stable, the texts are not.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageReport {
    pub stage: Stage,
    pub state: StageState,
    pub code: String,
    pub message: String,
    /// What the user can do now.
    pub next: Option<String>,
}

/// The default search location as the agent route answered for it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestedLocation {
    pub kind: LocationKind,
    pub name: String,
    /// Its folders that agents may read.
    pub folders: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineRange {
    pub start: u64,
    pub end: u64,
}

/// The passage that the test opened again.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenedCitation {
    pub path: String,
    /// Null for a place in a document.
    pub lines: Option<LineRange>,
}

/// A signed-in owner's observation of AIRK's entry in one known file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClientStatus {
    pub client: Client,
    pub file: Option<String>,
    pub chosen_by: Option<FileChosenBy>,
    pub in_settings_file: bool,
    pub configured_scope: Option<String>,
    pub default: Option<DefaultLocation>,
    pub issue: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionReport {
    pub client: Client,
    pub scope: Scope,
    pub file: String,
    /// From AIRK's entry; null until the endpoint stage found it.
    pub server_key: Option<String>,
    pub url: Option<String>,
    pub configured_scope: Option<String>,
    /// Only the agent route fills these two and `citation`.
    pub location: Option<TestedLocation>,
    pub tools: Option<u32>,
    /// All five stages passed.
    pub verified: bool,
    /// Always the five stages, in their order.
    pub stages: Vec<StageReport>,
    pub citation: Option<OpenedCitation>,
    pub note: String,
}

impl ConnectionReport {
    /// The stage that ended the test.
    pub fn ended_at(&self) -> Option<&StageReport> {
        self.stages
            .iter()
            .find(|stage| stage.state != StageState::Passed)
    }
}

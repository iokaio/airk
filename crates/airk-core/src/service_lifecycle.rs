// SPDX-License-Identifier: Apache-2.0
//! Trusted host lifecycle intent; this is never an MCP capability.
use crate::{
    identity::{Incarnation, Sha256Digest},
    service_records::RequestKey,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleAction {
    Stop,
    Restart,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleRequest {
    pub caller: Incarnation,
    pub key: RequestKey,
    pub action: LifecycleAction,
    pub expected_instance: Incarnation,
    pub runtime: Sha256Digest,
    pub manager: bool,
}

/// Whether the service stays running while nothing needs it. `from` is the
/// value that the user saw; another saved value refuses the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeepRunningChange {
    pub from: bool,
    pub to: bool,
}

/// What keeps the service running now, also when it need not stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ServiceNeed {
    /// AIRK watches at least one folder for changes. A new folder is watched.
    WatchedFolders,
    /// A read, a job or a change is running or waits, or an update of AIRK has
    /// been prepared and is not settled yet.
    Work,
    /// An agent or a browser has an open connection.
    Connection,
    /// Somebody is signed in to the AIRK pages of this service.
    BrowserSession,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecyclePhase {
    Draining,
    Starting,
    Complete,
    Abandoned,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleRecord {
    pub id: Sha256Digest,
    pub request: LifecycleRequest,
    pub phase: LifecyclePhase,
}

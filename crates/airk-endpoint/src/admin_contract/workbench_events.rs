// SPDX-License-Identifier: Apache-2.0
//! Closed I3 event, page bootstrap and renewal contract shapes.
use airk_core::{
    identity::Incarnation,
    service_events::workbench::{
        WorkbenchEventScope, WorkbenchEventSnapshot, WorkbenchNativeEvent,
    },
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{AdminCode, EventStreamRequest, schema};

pub const WORKBENCH_PAGE_HEADER: &str = "x-airk-workbench-page";
pub const WORKBENCH_PAGE_BOOTSTRAP_PATH: &str = "/admin/api/v1/workbench/bootstrap";
pub const WORKBENCH_PAGE_RENEW_PATH: &str = "/admin/api/v1/workbench/renew";
pub const WORKBENCH_PAGE_LEASE_MS: u64 = 30_000;

/// The legacy shape and its stream contract stay separate.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum AdminEventStreamRequest {
    Management(EventStreamRequest),
    Workbench(WorkbenchEventStreamRequest),
}

pub fn decode_event_stream_request(body: &[u8]) -> Result<AdminEventStreamRequest, AdminCode> {
    serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)
}

/// This wrapper is mutually exclusive with the legacy top-level cursor request.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchEventStreamRequest {
    pub workbench: WorkbenchEventSubscription,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum WorkbenchEventSubscription {
    Resume(WorkbenchEventResume),
    Start(WorkbenchEventStart),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchEventResume {
    pub scope: WorkbenchEventScope,
    #[schemars(schema_with = "schema::incarnation")]
    pub cursor: Incarnation,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchEventStart {
    pub scope: WorkbenchEventScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<WorkbenchReplayStart>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchReplayStart {
    Retained,
    Current,
}

#[derive(Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchStreamLine {
    Event {
        #[schemars(schema_with = "schema::incarnation")]
        cursor: Incarnation,
        event: WorkbenchNativeEvent,
    },
    Checkpoint {
        #[schemars(schema_with = "schema::incarnation")]
        cursor: Incarnation,
        snapshot: WorkbenchEventSnapshot,
    },
    Resync {
        reason: WorkbenchStreamResync,
    },
    Closing {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchStreamResync {
    Overflow,
    CursorUnavailable,
    NativeGap,
    ScopeEnded,
    OwnerEnded,
    SessionExpired,
    SessionEnded,
    ServiceRestarted,
}

/// Explicit page open and single-use bind. A pending launch names no agent turn.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchPageBootstrapRequest {
    Prepare {},
    Bind {
        #[schemars(schema_with = "schema::secret")]
        bootstrap: String,
    },
}

/// The successful Admin envelope's result. Both secrets are response-body only.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchPageBootstrapResult {
    Prepared {
        #[schemars(schema_with = "schema::secret")]
        bootstrap: String,
        expires_in_ms: u64,
    },
    Bound {
        #[schemars(schema_with = "schema::secret")]
        page_credential: String,
        #[schemars(schema_with = "schema::incarnation")]
        owner_id: Incarnation,
        lease_ms: u64,
    },
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "schema", deny_unknown_fields)]
pub enum WorkbenchPageRenewRequest {
    #[serde(rename = "airk.workbench.page-renew/1")]
    V1 {},
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "schema", deny_unknown_fields)]
pub enum WorkbenchPageRenewResult {
    #[serde(rename = "airk.workbench.page-renew/1")]
    V1 {
        #[schemars(schema_with = "schema::incarnation")]
        owner_id: Incarnation,
        lease_ms: u64,
    },
}

#[cfg(test)]
mod cases;
#[cfg(test)]
mod launch_proposal;

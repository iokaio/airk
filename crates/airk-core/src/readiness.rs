// SPDX-License-Identifier: Apache-2.0
//! Discovery readiness and old-format refusals for an index.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The selected database predates the lexical index format.
#[derive(Clone, Copy, Debug)]
pub struct IncompatibleIndex;

impl IncompatibleIndex {
    pub const CODE: &'static str = "index_old_format";
    const MESSAGE: &'static str = "The saved index requires a fresh rebuild.";

    pub fn receipt(self) -> Value {
        json!({"error": {
            "schema": "airk.index.refusal/2",
            "code": Self::CODE,
            "message": Self::MESSAGE,
            "retryable": false,
        }})
    }

    pub fn matches_receipt(error: &Value) -> bool {
        *error == Self.receipt()["error"]
    }
}

impl std::fmt::Display for IncompatibleIndex {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(Self::MESSAGE)
    }
}

impl std::error::Error for IncompatibleIndex {}
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub enum IndexProgressSchema {
    #[default]
    #[serde(rename = "airk.index.progress/2")]
    V2,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct IndexProgress {
    pub schema: IndexProgressSchema,
    pub collection: String,
    pub phase: &'static str,
    pub revision: Option<String>,
    pub processed_artifacts: u64,
    pub committed_artifacts: u64,
    pub total_artifacts: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveryReadiness {
    pub version: u32,
    pub state: DiscoveryState,
    pub epoch: Option<crate::identity::Incarnation>,
    pub processed_artifacts: u64,
    pub committed_artifacts: u64,
    /// Unknown until a complete, validated scan permits the absence sweep.
    pub total_artifacts: Option<u64>,
    pub failure: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryState {
    Pending,
    Partial,
    Paused,
    Ready,
    Failed,
}

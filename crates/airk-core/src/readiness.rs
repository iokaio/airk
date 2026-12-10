// SPDX-License-Identifier: Apache-2.0
//! Declared semantic coverage for one committed current revision.
use crate::identity::Sha256Digest;
use serde::{Deserialize, Serialize};

/// Stable refusal shared by evidence and Management surfaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorEngineReindexRequired {
    pub collection: String,
    pub indexed_revision: crate::identity::RevisionToken,
    pub recorded_engine: Option<String>,
}

impl VectorEngineReindexRequired {
    pub const CODE: &'static str = "vector_engine_reindex_required";
    pub const MESSAGE: &'static str = "This index was built with a previous vector engine. Open Management and reindex it to search again.";

    pub fn receipt(&self) -> serde_json::Value {
        let mut error = serde_json::json!({
            "code": Self::CODE,
            "message": Self::MESSAGE,
            "collection": self.collection,
            "indexed_revision": self.indexed_revision,
            "expected_engine": crate::embedding::CANDLE_ENGINE_ID,
            "action": "reindex",
            "retryable": false
        });
        if let Some(engine) = &self.recorded_engine {
            error["recorded_engine"] = engine.clone().into();
        }
        serde_json::json!({"error": error})
    }
}
impl std::fmt::Display for VectorEngineReindexRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(Self::MESSAGE)
    }
}
impl std::error::Error for VectorEngineReindexRequired {}

#[derive(Clone, Debug, Default, Serialize)]
pub struct IndexProgress {
    pub collection: String,
    pub phase: &'static str,
    pub revision: Option<String>,
    pub processed_artifacts: u64,
    pub committed_artifacts: u64,
    pub total_artifacts: Option<u64>,
    pub selected_artifacts: Option<u64>,
    pub completed_artifacts: Option<u64>,
    pub completed_units: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemanticState {
    /// Saved evidence exists, but its historical semantic pipeline cannot be served.
    Unavailable,
    Disabled,
    Pending,
    Partial,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultSearchPolicy {
    #[default]
    PartialHybrid,
    LexicalWhilePending,
    RequireComplete,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SemanticReadiness {
    pub version: u32,
    pub state: SemanticState,
    pub default_search_policy: DefaultSearchPolicy,
    pub selected_artifacts: u64,
    pub completed_artifacts: u64,
    pub selected_units: Option<u64>,
    pub completed_units: u64,
    pub first_ready_unix_ms: Option<u64>,
    pub fully_ready_unix_ms: Option<u64>,
    pub selection_digest: Option<Sha256Digest>,
    pub pipeline_digest: Option<Sha256Digest>,
    pub failure: Option<String>,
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

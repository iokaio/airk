// SPDX-License-Identifier: Apache-2.0
//! Declared semantic coverage for one committed current revision.
use crate::identity::Sha256Digest;
use serde::{Deserialize, Serialize};

/// Engine and pipeline of the committed vector matrix in a selected publication.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VectorIdentity {
    pub engine_id: String,
    pub pipeline_digest: Sha256Digest,
}

/// Stable refusal shared by evidence and Management surfaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VectorEngineReindexRequired {
    code: String,
    message: String,
    pub collection: String,
    #[schemars(with = "String")]
    pub indexed_revision: crate::identity::RevisionToken,
    expected_engine: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded_engine: Option<String>,
    action: String,
    retryable: bool,
}

impl VectorEngineReindexRequired {
    pub const CODE: &'static str = "vector_engine_reindex_required";
    pub const MESSAGE: &'static str = "This index was built with a previous vector engine. Open Management and reindex it to search again.";

    pub fn new(
        collection: String,
        indexed_revision: crate::identity::RevisionToken,
        recorded_engine: Option<String>,
    ) -> Self {
        Self {
            code: Self::CODE.into(),
            message: Self::MESSAGE.into(),
            collection,
            indexed_revision,
            expected_engine: crate::embedding::CANDLE_ENGINE_ID.into(),
            recorded_engine,
            action: "reindex".into(),
            retryable: false,
        }
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        let identifier = |s: &str| {
            (1..=64).contains(&s.len())
                && s.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_')
                })
        };
        anyhow::ensure!(
            identifier(&self.collection)
                && self.recorded_engine.as_deref().is_none_or(identifier)
                && self.code == Self::CODE
                && self.message == Self::MESSAGE
                && self.expected_engine == crate::embedding::CANDLE_ENGINE_ID
                && self.action == "reindex"
                && !self.retryable,
            "invalid previous-engine refusal"
        );
        Ok(())
    }

    pub fn receipt(&self) -> serde_json::Value {
        serde_json::json!({"error": self})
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

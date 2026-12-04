// SPDX-License-Identifier: Apache-2.0

use super::{Backend, Target, Vendor};
use crate::identity::Sha256Digest;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

pub const MODEL_NAME: &str = "Qwen3-Reranker-0.6B";
pub const SEARCH_KEY: &str = "workbench.scoring.search";
pub const CONTEXT_KEY: &str = "workbench.scoring.screenContext";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    /// The owner accepted the download for this exact offer and settings revision.
    Enable {
        expected_revision: String,
        profile_sha256: Sha256Digest,
        purpose: ScoringUse,
    },
    Provision {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
    Import {
        expected_revision: String,
        profile_sha256: Sha256Digest,
        directory: String,
    },
    Cancel {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
    Recover {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
    Remove {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoringUse {
    Search,
    ScreenContext,
}

impl ScoringUse {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Search => SEARCH_KEY,
            Self::ScreenContext => CONTEXT_KEY,
        }
    }
}

impl Request {
    pub fn owner_binding(&self) -> Option<(&str, Sha256Digest)> {
        match self {
            Self::Status => None,
            Self::Enable {
                expected_revision,
                profile_sha256,
                ..
            }
            | Self::Provision {
                expected_revision,
                profile_sha256,
            }
            | Self::Import {
                expected_revision,
                profile_sha256,
                ..
            }
            | Self::Cancel {
                expected_revision,
                profile_sha256,
            }
            | Self::Recover {
                expected_revision,
                profile_sha256,
            }
            | Self::Remove {
                expected_revision,
                profile_sha256,
            } => Some((expected_revision.as_str(), *profile_sha256)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringAvailability")]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Unavailable,
    Unverified,
    Verified,
}

impl Availability {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unavailable => "Unavailable",
            Self::Unverified => "Unverified",
            Self::Verified => "Verified · Matches this build's pinned fingerprints",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringRouteStatus")]
#[serde(deny_unknown_fields)]
pub struct RouteStatus {
    pub vendor: Vendor,
    pub backend: Backend,
    pub availability: Availability,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionPhase {
    Absent,
    Running,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionSource {
    HuggingFace,
    GithubRelease,
    Import,
    VerifiedCache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionFailure {
    Canceled,
    StaleSettings,
    SourceUnavailable,
    Integrity,
    ImportRefused,
    StoragePressure,
    CacheRefused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcquisitionStatus {
    pub phase: AcquisitionPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AcquisitionSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<AcquisitionFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringDownload")]
#[serde(deny_unknown_fields)]
pub struct DownloadOffer {
    pub profile_id: String,
    pub model: String,
    pub bytes: u64,
    pub adapter: String,
    pub backend: Backend,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringStatus")]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub schema: String,
    pub configuration_revision: String,
    pub search_enabled: bool,
    pub screen_context_enabled: bool,
    #[schemars(required, schema_with = "nullable_target")]
    pub target: Option<Target>,
    pub routes: Vec<RouteStatus>,
    #[schemars(required, schema_with = "nullable_offer")]
    pub offer: Option<Sha256Digest>,
    pub ordinary_retrieval: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<DownloadOffer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquisition: Option<AcquisitionStatus>,
}

/// The optional ordering of a canonical frozen Search reply. Positions index
/// its untouched ordinary hit list (or the combined ordinary ranking).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScoredSearchPosition {
    pub ordinary_rank: usize,
    pub score: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadRefusal {
    Unsupported,
    ModelAbsent,
    Integrity,
    InsufficientHostMemory,
    InsufficientDiscreteMemory,
    InsufficientSharedMemory,
    SharedBudgetUnavailable,
    Budget,
    Busy,
    TimedOut,
    ConfigurationChanged,
    Runtime,
}

impl From<super::MemoryFitRefusal> for ReadRefusal {
    fn from(reason: super::MemoryFitRefusal) -> Self {
        use super::MemoryFitRefusal;
        match reason {
            MemoryFitRefusal::InsufficientHostMemory => Self::InsufficientHostMemory,
            MemoryFitRefusal::InsufficientDiscreteMemory => Self::InsufficientDiscreteMemory,
            MemoryFitRefusal::InsufficientSharedMemory => Self::InsufficientSharedMemory,
            MemoryFitRefusal::SharedBudgetUnavailable => Self::SharedBudgetUnavailable,
        }
    }
}

/// Optional metadata in the tool envelope. The original canonical response
/// and its delivery receipt stay intact, including original text and order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchSearchScoring")]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum SearchScoring {
    Scored {
        scope: crate::scoped_reads::ScopeSelectionObservation,
        profile_sha256: Sha256Digest,
        availability: Availability,
        ordinary_count: usize,
        scored: Vec<ScoredSearchPosition>,
    },
    Ordinary {
        scope: crate::scoped_reads::ScopeSelectionObservation,
        reason: ReadRefusal,
    },
}

pub const SEARCH_SCORING_META: &str = "airk.workbench.search-scoring/1";

impl SearchScoring {
    /// Decode the additive metadata from the existing MCP tool envelope.
    pub fn from_tool_result(result: &serde_json::Value) -> Option<Self> {
        serde_json::from_value(result.get("_meta")?.get(SEARCH_SCORING_META)?.clone()).ok()
    }
}

fn nullable_target(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<Option<Target>>()
}

fn nullable_offer(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": ["string", "null"], "pattern": "^[0-9a-f]{64}$"})
}

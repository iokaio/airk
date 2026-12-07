// SPDX-License-Identifier: Apache-2.0

use super::{Backend, Target, Vendor};
use crate::identity::{Incarnation, Sha256Digest};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};

pub const SEARCH_KEY: &str = "workbench.scoring.search";
pub const CONTEXT_KEY: &str = "workbench.scoring.screenContext";
/// Default on. Off keeps scoring on the built-in CPU route.
pub const GPU_KEY: &str = "workbench.scoring.gpu";
pub const STATUS_SCHEMA: &str = "airk.workbench.scoring-status/2";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    ScoreScreenContext {
        query: String,
        ordinary_count: usize,
        candidates: Vec<ContextCandidate>,
    },
}

impl Request {
    pub const fn requires_owner(&self) -> bool {
        matches!(self, Self::ScoreScreenContext { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextCandidate {
    pub item_id: Incarnation,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchContextScoring")]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContextScoring {
    Disabled,
    Ordinary {
        reason: ReadRefusal,
    },
    Scored {
        #[schemars(with = "String")]
        profile_sha256: Sha256Digest,
        #[schemars(with = "Vec<String>")]
        ranked_item_ids: Vec<Incarnation>,
        ordinary_count: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchContextSelection")]
#[serde(deny_unknown_fields)]
pub struct ContextSelection {
    pub scoring: ContextScoring,
    #[schemars(with = "Vec<String>")]
    pub ordinary_selected_item_ids: Vec<Incarnation>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringVerification")]
#[serde(rename_all = "snake_case")]
pub enum Verification {
    Unchecked,
    Verified,
    Missing,
    IntegrityFailed,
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
    pub model: String,
    pub model_revision: String,
    #[schemars(with = "String")]
    pub catalog_sha256: Sha256Digest,
    pub verification: Verification,
    #[schemars(required, schema_with = "nullable_route")]
    pub active_route: Option<RouteStatus>,
    /// Why scoring is not using a GPU route. Absent while a GPU route is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<FallbackReason>,
    pub ordinary_retrieval: bool,
}

/// The typed reason the built-in INT8 CPU route carries scoring instead of a
/// GPU route. Contract decision under decisions 76 and 83.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringFallbackReason")]
#[serde(rename_all = "snake_case")]
pub enum FallbackReason {
    /// This build or architecture has no GPU route, so nothing can be installed to enable one.
    NoGpuRoute,
    /// The owner turned the GPU scoring route off in settings.
    DisabledBySetting,
    /// The operating system is older than the GPU route requires.
    OsUnsupported,
    /// A user-installed prerequisite, such as CUDA or cuDNN, is absent.
    PrerequisiteMissing,
    /// A user-installed prerequisite is present but not the pinned version or bytes.
    PrerequisiteMismatch,
    /// The execution provider could not be loaded or registered.
    ProviderLoadFailed,
    /// The GPU graph failed its pinned length and SHA-256 check.
    ModelVerificationFailed,
    /// No admissible GPU device was found.
    DeviceUnavailable,
    /// The host or device lacks the memory the GPU route needs.
    InsufficientMemory,
    /// The GPU session failed to open, or its inference failed.
    SessionFailed,
    /// The GPU route is loading in the background. CPU carries scoring until
    /// the GPU session is resident.
    GpuWarming,
}

impl FallbackReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoGpuRoute => "no_gpu_route",
            Self::DisabledBySetting => "disabled_by_setting",
            Self::OsUnsupported => "os_unsupported",
            Self::PrerequisiteMissing => "prerequisite_missing",
            Self::PrerequisiteMismatch => "prerequisite_mismatch",
            Self::ProviderLoadFailed => "provider_load_failed",
            Self::ModelVerificationFailed => "model_verification_failed",
            Self::DeviceUnavailable => "device_unavailable",
            Self::InsufficientMemory => "insufficient_memory",
            Self::SessionFailed => "session_failed",
            Self::GpuWarming => "gpu_warming",
        }
    }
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
    ProviderUnavailable,
    ProviderPlacement,
    UntrustedLibraryLocation,
    PrerequisiteMissing,
    PrerequisiteMismatch,
    DriverMismatch,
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

fn nullable_route(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<Option<RouteStatus>>()
}

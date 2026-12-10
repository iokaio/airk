// SPDX-License-Identifier: Apache-2.0
//! Typed provenance and coverage of the two combined agent code reads.
use crate::{
    agent_assist::tools::{FindRequest, LineRange, RelatedRequest},
    index_catalog::{IndexId, ScopeAtom, SourceRootId, relative_path},
    scoped_reads::ScopedSourceProjection,
    service_resources::{WORKER_START_EXHAUSTED, WORKER_START_EXHAUSTED_MESSAGE},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{MemberAllocation, RankedOrigin, SharedBudgets};

pub const AGENT_EVIDENCE_SCHEMA: &str = "airk.combined.agent-evidence/1";

/// The public form of a member error with no source detail.
pub fn agent_member_error(code: &str) -> serde_json::Value {
    if code == WORKER_START_EXHAUSTED {
        return serde_json::json!({"error": {
            "code": WORKER_START_EXHAUSTED,
            "message": WORKER_START_EXHAUSTED_MESSAGE,
            "query_submitted": false,
            "retryable": false
        }});
    }
    let (code, message) = match code {
        "index_unavailable" => ("index_unavailable", "No current publication."),
        "scope_refused" => (
            "scope_refused",
            "The admitted source scope refused this read.",
        ),
        "invalid_input" => ("invalid_input", "Invalid agent code arguments."),
        "originating_index_required" => (
            "originating_index_required",
            "Select the originating index for this file target.",
        ),
        "origin_publication_expired" => (
            "origin_publication_expired",
            "The originating publication has expired.",
        ),
        "member_deadline_exhausted" => (
            "member_deadline_exhausted",
            "The member did not answer within its deadline.",
        ),
        "source_projection_expired" => (
            "source_projection_expired",
            "The member publication could not be authenticated.",
        ),
        _ => (
            "member_observation_unavailable",
            "The member read is unavailable.",
        ),
    };
    serde_json::json!({"error": {"code": code, "message": message}})
}

#[derive(Deserialize, Serialize)]
struct SourceErrorDetail {
    source_root_id: SourceRootId,
    source_relative_path: String,
}

/// Project only the typed locator from a native member diagnostic. A private
/// diagnostic's message and other fields can contain arbitrary paths or secrets.
pub fn sanitize_agent_member_error(
    native: &serde_json::Value,
    scope: &[ScopeAtom],
) -> serde_json::Value {
    if native["code"] == crate::readiness::VectorEngineReindexRequired::CODE
        && let Ok(refusal) = crate::readiness::VectorEngineReindexRequired::deserialize(native)
        && refusal.validate().is_ok()
    {
        return refusal.receipt();
    }
    let mut public = agent_member_error(native["code"].as_str().unwrap_or_default());
    if let Some(detail) = native
        .get("detail")
        .and_then(|value| SourceErrorDetail::deserialize(value).ok())
    {
        let path = &detail.source_relative_path;
        if relative_path(path, false).is_ok()
            && !path.chars().any(char::is_control)
            && scope
                .iter()
                .any(|atom| atom.matches_canonical(detail.source_root_id, path))
        {
            public["error"]["detail"] = serde_json::json!(detail);
        }
    }
    public
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentCodeOperation {
    FindCode,
    RelatedCode,
}

impl AgentCodeOperation {
    pub fn from_tool(tool: &str) -> Option<Self> {
        match tool {
            "airk_find_code" | "find_code" => Some(Self::FindCode),
            "airk_related_code" | "related_code" => Some(Self::RelatedCode),
            _ => None,
        }
    }

    pub fn default_limit(self) -> usize {
        match self {
            Self::FindCode => 8,
            Self::RelatedCode => 10,
        }
    }

    pub fn deadline_ms(self, requested: Option<u64>) -> u64 {
        match self {
            Self::FindCode => 5_000,
            Self::RelatedCode => requested.unwrap_or(15_000).min(30_000),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AgentCodeRequest {
    FindCode(FindRequest),
    RelatedCode(RelatedRequest),
}

impl AgentCodeRequest {
    pub fn operation(&self) -> AgentCodeOperation {
        match self {
            Self::FindCode(_) => AgentCodeOperation::FindCode,
            Self::RelatedCode(_) => AgentCodeOperation::RelatedCode,
        }
    }
}

/// An authenticated worker's observation, kept off the public wire.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AgentCodeMemberRead {
    /// A failed read carries only a sanitized native error. An observation-only
    /// request carries null.
    pub result: serde_json::Value,
    pub projection: Option<ScopedSourceProjection>,
    /// Pre-relocation inclusive ranges in primary result order.
    pub indexed_ranges: Vec<LineRange>,
    pub source_check_limited: bool,
}

/// A private child request. A missing query observes publication without running a read.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AgentCodeMemberRequest {
    pub query: Option<AgentCodeRequest>,
    pub allocation: MemberAllocation,
    pub origin_publication: Option<crate::identity::RevisionToken>,
    pub allow_path_target: bool,
    pub reply_detail: Option<crate::reply::ReplyDetail>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentEvidence {
    pub schema: String,
    pub operation: AgentCodeOperation,
    pub effective_budget: SharedBudgets,
    pub members: Vec<AgentMemberEvidence>,
    pub continuation: AgentContinuation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum AgentContinuation {
    Complete,
    Unavailable { reason: AgentContinuationReason },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentContinuationReason {
    IncompleteMemberCoverage,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentMemberEvidence {
    #[schemars(with = "String")]
    pub index_id: IndexId,
    #[schemars(with = "Vec<String>")]
    pub admitted_source_root_ids: Vec<SourceRootId>,
    pub coverage: AgentCoverage,
    pub reasons: Vec<AgentCoverageReason>,
    pub locations: Vec<AgentLocation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentCoverage {
    Complete,
    Partial,
    Unavailable,
    Unqueried,
}

#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AgentCoverageReason {
    CountLimit,
    ByteLimit,
    Deadline,
    SourceCheckLimit,
    SourceUnconfirmed,
    RootUnavailable,
    MemberUnavailable,
    SharedBudgetExhausted,
    MemberNotQueried,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentLocation {
    pub result_pointer: String,
    pub origin: RankedOrigin,
    pub indexed_range: LineRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_range: Option<LineRange>,
    pub source_state: AgentSourceState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentSourceState {
    Current,
    Moved,
    Unchecked,
    IndexedOnly,
}

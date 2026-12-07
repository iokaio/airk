// SPDX-License-Identifier: Apache-2.0

use super::{Backend, Target, Vendor};
use crate::identity::{Incarnation, Sha256Digest};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};

pub const SEARCH_KEY: &str = "workbench.scoring.search";
pub const CONTEXT_KEY: &str = "workbench.scoring.screenContext";
pub const STATUS_SCHEMA: &str = "airk.workbench.scoring-status/3";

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
        /// The scored items, best first. Fewer than `eligible_count` means
        /// the time limit ended scoring early; the rest stay unscored.
        #[schemars(with = "Vec<String>")]
        ranked_item_ids: Vec<Incarnation>,
        ordinary_count: usize,
        /// The leading candidates offered for scoring, at most eight.
        eligible_count: usize,
        /// Items scored on a shortened passage. Each item keeps its full text.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        truncated: Vec<ContextTruncation>,
        /// Present when the query was scored on its first N tokens.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scored_query_tokens: Option<u32>,
    },
}

/// One Screen context item that was scored on the first N tokens of its
/// passage because the pair exceeded the model input (decision 86).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchContextTruncation")]
#[serde(deny_unknown_fields)]
pub struct ContextTruncation {
    #[schemars(with = "String")]
    pub item_id: Incarnation,
    pub scored_passage_tokens: u32,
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
    pub ordinary_retrieval: bool,
}

/// The optional ordering of a canonical frozen Search reply. Positions index
/// its untouched ordinary hit list (or the combined ordinary ranking).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScoredSearchPosition {
    pub ordinary_rank: usize,
    pub score: f32,
    /// Present when the pair exceeded the model input: the hit was scored on
    /// the first N tokens of its passage. The hit keeps its full text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scored_passage_tokens: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadRefusal {
    Unsupported,
    ModelAbsent,
    Integrity,
    InsufficientHostMemory,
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
        /// The leading hits offered for scoring, at most eight.
        eligible_count: usize,
        /// The scored hits, best first. Fewer than `eligible_count` means the
        /// time limit ended scoring early; the rest keep their ordinary order.
        scored: Vec<ScoredSearchPosition>,
        /// Present when the query was scored on its first N tokens.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scored_query_tokens: Option<u32>,
    },
    Ordinary {
        scope: crate::scoped_reads::ScopeSelectionObservation,
        reason: ReadRefusal,
    },
}

pub const SEARCH_SCORING_META: &str = "airk.workbench.search-scoring/1";

/// The plain-text coverage disclosures every native surface shows with a
/// scored result (decision 86): scoring that the time limit ended early,
/// passages scored on their leading tokens, and a shortened query.
/// `shortened` names each such item and its scored passage tokens.
pub fn coverage_notes(
    purpose: ScoringUse,
    scored: usize,
    eligible: usize,
    shortened: &[(String, u32)],
    query_tokens: Option<u32>,
) -> Vec<String> {
    let mut notes = Vec::new();
    if scored < eligible {
        let (noun, rest) = match purpose {
            ScoringUse::Search => ("results", "are in ordinary order"),
            ScoringUse::ScreenContext => ("screen items", "are unscored"),
        };
        notes.push(format!(
            "Scored {scored} of the first {eligible} {noun} before the time limit; the rest {rest}."
        ));
    }
    if !shortened.is_empty() {
        let items = shortened
            .iter()
            .map(|(name, tokens)| format!("{name} ({tokens} tokens)"))
            .collect::<Vec<_>>()
            .join(", ");
        notes.push(format!(
            "Long passages were scored on their first tokens: {items}."
        ));
    }
    if let Some(tokens) = query_tokens {
        notes.push(format!(
            "The query was scored on its first {tokens} tokens."
        ));
    }
    notes
}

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

// SPDX-License-Identifier: Apache-2.0
//! The two agent tools' shapes: `find_code` (`airk.agent.find/1`) and
//! `related_code` (`airk.agent.related/1`), decisions A9 to A12 of
//! `CONTRACT.md`. The lookups are the kernel's (`airk-kernel/src/agent_assist/`).
use super::{FileRole, LinkEvidence, TestCommand};
use serde::{Deserialize, Serialize};

pub const FIND_SCHEMA: &str = "airk.agent.find/1";
pub const RELATED_SCHEMA: &str = "airk.agent.related/1";

/// Time limits (section 6.10, "Time limits"; decision A11).
pub const FIND_LIMIT_MS: u64 = 5_000;
pub const RELATED_LIMIT_MS: u64 = 15_000;
pub const RELATED_MAX_DEADLINE_MS: u64 = 30_000;

pub const FIND_DEFAULT_LIMIT: usize = 8;
pub const FIND_MAX_LIMIT: usize = 32;
pub const MAX_QUERY_BYTES: usize = 512;
pub const MAX_CHANGE_BYTES: usize = 1_024;
/// Concise and detailed reply caps in bytes of JSON (decision A10).
pub const FIND_CONCISE_BYTES: usize = 8 * 1024;
pub const RELATED_CONCISE_BYTES: usize = 12 * 1024;
pub const DETAIL_BYTES: usize = 32 * 1024;
/// Candidates needed before the local model may reorder (decision A12).
pub const RERANK_MIN_CANDIDATES: usize = 12;

/// The typed error of both tools (decision A11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentToolErrorCode {
    InvalidInput,
    ScopeRefused,
    IndexUnavailable,
    OriginatingIndexRequired,
    NotIndexed,
    Stale,
    UnsupportedFormat,
    UseFileTools,
    SourceUnverified,
}

impl AgentToolErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::ScopeRefused => "scope_refused",
            Self::IndexUnavailable => "index_unavailable",
            Self::OriginatingIndexRequired => "originating_index_required",
            Self::NotIndexed => "not_indexed",
            Self::Stale => "stale",
            Self::UnsupportedFormat => "unsupported_format",
            Self::UseFileTools => "use_file_tools",
            Self::SourceUnverified => "source_unverified",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentToolError {
    pub code: AgentToolErrorCode,
    pub message: String,
}

impl AgentToolError {
    pub fn invalid(message: impl Into<String>) -> anyhow::Error {
        Self {
            code: AgentToolErrorCode::InvalidInput,
            message: message.into(),
        }
        .into()
    }
    pub fn unavailable(message: impl Into<String>) -> anyhow::Error {
        Self {
            code: AgentToolErrorCode::IndexUnavailable,
            message: message.into(),
        }
        .into()
    }
    /// `{"error": {"code", "message"}}`.
    pub fn body(&self) -> serde_json::Value {
        serde_json::json!({"error": {"code": self.code.as_str(), "message": self.message}})
    }
}

impl std::fmt::Display for AgentToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for AgentToolError {}

/// What a `find_code` location matched.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FindKind {
    Definition,
    Uses,
    Text,
}

/// Whether a reply found anything; none of these is a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Found,
    NothingFound,
    NotIndexed,
}

/// Live confirmation of one location (capability 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Live {
    /// The working file is the indexed one.
    Current,
    /// The working file changed; the location was found again and its range shifted.
    Moved,
    /// Not confirmed against the working file (`tools.liveCheck` sampled or off; decision A14).
    Unchecked,
}

/// Which bound stopped the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitReached {
    Time,
    Size,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LineRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindRequest {
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FindKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default)]
    pub detail: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindResult {
    pub path: String,
    pub line: usize,
    pub kind: FindKind,
    pub role: FileRole,
    /// The enclosing definition's name and range, when one is indexed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<LineRange>,
    pub live: Live,
    /// For a definition: places the lexical index finds the name, other than its definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub first_uses: Vec<String>,
    /// For a definition: covering test files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindReply {
    pub schema: String,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FindKind>,
    pub revision: String,
    pub outcome: Outcome,
    pub results: Vec<FindResult>,
    pub total: usize,
    pub dropped: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_reached: Option<LimitReached>,
    /// The settings that produced the reply (decision A14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<super::hook::SettingsStamp>,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    #[default]
    Change,
    Trace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<Purpose>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<u64>,
    #[serde(default)]
    pub detail: bool,
}

/// The role a related location plays, from the edge that reached it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelatedRole {
    Definition,
    Caller,
    Callee,
    Configuration,
    Document,
    Step,
}

/// Whether an edge is a fact (the called name has one definition in scope) or a candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeBasis {
    Fact,
    Candidate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    Rule,
    Model,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedTarget {
    pub path: String,
    pub range: LineRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedLocation {
    pub path: String,
    pub range: LineRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub role: RelatedRole,
    pub file_role: FileRole,
    pub why: String,
    pub basis: EdgeBasis,
    pub live: Live,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedTest {
    pub path: String,
    pub evidence: LinkEvidence,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedReply {
    pub schema: String,
    pub purpose: Purpose,
    pub revision: String,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<RelatedTarget>,
    pub locations: Vec<RelatedLocation>,
    pub more: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<RelatedTest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<TestCommand>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
    pub order: Order,
    pub dropped: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_reached: Option<LimitReached>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The settings that produced the reply (decision A14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<super::hook::SettingsStamp>,
}

/// A query that is one name (`Widget`, `app.Widget`, `crate::Widget`): its last segment.
/// Anything else is a phrase and is searched as text.
pub fn query_name(query: &str) -> Option<&str> {
    let query = query.trim();
    let identifier = |part: &str| {
        let mut chars = part.chars();
        chars
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
            && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    };
    let parts: Vec<&str> = query.split(['.', ':']).filter(|p| !p.is_empty()).collect();
    (!parts.is_empty() && parts.iter().all(|p| identifier(p))).then(|| *parts.last().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_its_last_segment_and_a_phrase_is_not_a_name() {
        assert_eq!(query_name("WidgetBuilder"), Some("WidgetBuilder"));
        assert_eq!(query_name("app.WidgetBuilder"), Some("WidgetBuilder"));
        assert_eq!(query_name("crate::money::round_cents"), Some("round_cents"));
        assert_eq!(query_name("round cents"), None);
        assert_eq!(query_name("a-b"), None);
        assert_eq!(query_name(""), None);
    }

    #[test]
    fn typed_errors_carry_their_code() {
        let error = AgentToolError::invalid("limit must be 1..32");
        let typed = error.downcast_ref::<AgentToolError>().unwrap();
        assert_eq!(
            typed.body(),
            serde_json::json!({"error": {"code": "invalid_input", "message": "limit must be 1..32"}})
        );
    }

    #[test]
    fn replies_round_trip_with_their_literal_field_names() {
        let reply = FindReply {
            schema: FIND_SCHEMA.into(),
            query: "W".into(),
            kind: None,
            revision: "airk-r1:x".into(),
            outcome: Outcome::NothingFound,
            results: Vec::new(),
            total: 0,
            dropped: 0,
            changed: Vec::new(),
            limit_reached: Some(LimitReached::Time),
            settings: None,
        };
        let value = serde_json::to_value(&reply).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"schema":"airk.agent.find/1","query":"W","revision":"airk-r1:x",
                "outcome":"nothing_found","results":[],"total":0,"dropped":0,"limit_reached":"time"})
        );
        assert_eq!(serde_json::from_value::<FindReply>(value).unwrap(), reply);
    }
}

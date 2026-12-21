// SPDX-License-Identifier: Apache-2.0
//! The inputs of `find_code` and `related_code`, and the typed error of the
//! document read (`CONTRACT.md`). Both tools reply from the service's one
//! evidence executor: `airk.agent.find/2` and `airk.agent.related/2`.
use serde::{Deserialize, Serialize};

pub const MAX_QUERY_BYTES: usize = 512;
/// Concise and detailed reply caps of a document read, in bytes of JSON.
pub const CONCISE_BYTES: usize = 12 * 1024;
pub const DETAIL_BYTES: usize = 32 * 1024;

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
    SourceMissing,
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
            Self::SourceMissing => "source_missing",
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

/// Which bound stopped the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    #[default]
    Change,
    Trace,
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
}

// SPDX-License-Identifier: Apache-2.0
//! The optional search expression is a client input. Only the decoded fields
//! become part of the native evidence request.
use crate::evidence_read::{SearchInput, check_query_terms, validate_query_text};
use crate::result_page::{HitKind, MatchMode, ResultCategory, ResultFilters, ResultOrder};
use serde::{Deserialize, Serialize};
use std::{fmt, ops::Range};

mod formatter;
mod parser;
#[cfg(test)]
mod schema;
#[cfg(test)]
mod tests;

/// The signed-in browser and editor operation. It has no index or scope.
pub const SEARCH_EXPRESSION_OPERATION: &str = "airk.search-expression/1";
pub const MAX_EXPRESSION_BYTES: usize = 512;

macro_rules! vocabulary {
    ($names:ident, $read:ident, $write:ident, $ty:ident { $($variant:ident => $name:literal),+ $(,)? }) => {
        pub const $names: &[&str] = &[$($name),+];
        fn $read(name: &str) -> Option<$ty> {
            match name {
                $($name => Some($ty::$variant),)+
                _ => None,
            }
        }
        fn $write(value: $ty) -> &'static str {
            match value {
                $($ty::$variant => $name,)+
            }
        }
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Match,
    Kind,
    Language,
    Type,
    Ext,
}

vocabulary!(EXPRESSION_KEYS, read_key, write_key, Key {
    Match => "match",
    Kind => "kind",
    Language => "language",
    Type => "type",
    Ext => "ext",
});
vocabulary!(MATCH_VALUES, read_match, write_match, MatchMode {
    Terms => "terms",
    Phrase => "phrase",
    Exact => "exact",
});
vocabulary!(KIND_VALUES, read_kind, write_kind, HitKind {
    Definition => "definition",
    Reference => "reference",
    File => "file",
    Text => "text",
});
vocabulary!(TYPE_VALUES, read_type, write_type, ResultCategory {
    Code => "code",
    Tests => "tests",
    Configuration => "configuration",
    Documents => "documents",
    Misc => "misc",
});

/// The part of SearchInput supplied by an expression or the query builder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchExpressionFields {
    pub query: String,
    #[serde(default, rename = "match")]
    pub match_mode: MatchMode,
    #[serde(default)]
    pub kind: Option<HitKind>,
    #[serde(
        default,
        deserialize_with = "crate::result_page::deserialize_filter_fields"
    )]
    pub filters: ResultFilters,
}

impl SearchExpressionFields {
    /// Supply the independent controls as part of the ordinary native read.
    pub fn into_search_input(self, order: ResultOrder, limit: u32, detail: bool) -> SearchInput {
        SearchInput {
            query: self.query,
            match_mode: self.match_mode,
            kind: self.kind,
            filters: self.filters,
            order,
            limit,
            detail,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SearchExpressionRequest {
    Parse { expr: String },
    Format { fields: SearchExpressionFields },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum SearchExpressionReply {
    Success {
        expr: String,
        bytes: usize,
        fields: SearchExpressionFields,
    },
    Error {
        error: SearchExpressionError,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchExpressionField {
    Query,
    Match,
    Kind,
    Language,
    Type,
    Ext,
    ExcludeType,
    ExcludeExt,
}

impl Key {
    fn field(self, exclude: bool) -> SearchExpressionField {
        use SearchExpressionField as Field;
        match (self, exclude) {
            (Self::Match, _) => Field::Match,
            (Self::Kind, _) => Field::Kind,
            (Self::Language, _) => Field::Language,
            (Self::Type, false) => Field::Type,
            (Self::Type, true) => Field::ExcludeType,
            (Self::Ext, false) => Field::Ext,
            (Self::Ext, true) => Field::ExcludeExt,
        }
    }

    fn may_exclude(self) -> bool {
        matches!(self, Self::Type | Self::Ext)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchExpressionErrorCode {
    TooLong,
    MissingTarget,
    InvalidTarget,
    TooManyTerms,
    ExpectedSpace,
    InvalidWord,
    InvalidEscape,
    UnterminatedQuote,
    ReservedWord,
    NotCase,
    InvalidNegation,
    UnknownKey,
    MissingValue,
    InvalidValue,
    DuplicateValue,
    TooManyValues,
    Unrepresentable,
}

/// Neutral guidance. A parse range is zero-based, half-open UTF-8 bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchExpressionError {
    pub code: SearchExpressionErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<SearchExpressionField>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
}

impl SearchExpressionError {
    fn new(
        code: SearchExpressionErrorCode,
        message: &str,
        field: Option<SearchExpressionField>,
    ) -> Self {
        Self {
            code,
            message: message.to_owned(),
            field,
            start: None,
            end: None,
            replacement: None,
        }
    }

    fn at(mut self, range: Range<usize>) -> Self {
        self.start = Some(range.start);
        self.end = Some(range.end);
        self
    }

    fn replace_with(mut self, replacement: &str) -> Self {
        self.replacement = Some(replacement.to_owned());
        self
    }
}

impl fmt::Display for SearchExpressionError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let (Some(start), Some(end)) = (self.start, self.end) {
            write!(out, "Bytes [{start}, {end}): ")?;
        }
        out.write_str(&self.message)
    }
}

impl std::error::Error for SearchExpressionError {}

/// Decode one expression without reading any index.
///
/// # Errors
///
/// Returns the offending byte range and guidance for invalid syntax or fields.
pub fn parse(expr: &str) -> Result<SearchExpressionFields, SearchExpressionError> {
    parser::parse(expr)
}

/// Format query-builder fields with double quotes where the syntax requires
/// them, preserving the exact query and the order within each filter list.
///
/// # Errors
///
/// Refuses invalid fields or fields that cannot round-trip within the byte cap.
pub fn format(fields: &SearchExpressionFields) -> Result<String, SearchExpressionError> {
    formatter::format(fields)
}

/// Run the search-expression operation, with no I/O.
pub fn handle(request: SearchExpressionRequest) -> SearchExpressionReply {
    let result = match request {
        SearchExpressionRequest::Parse { expr } => parse(&expr).map(|fields| (expr, fields)),
        SearchExpressionRequest::Format { fields } => format(&fields).map(|expr| (expr, fields)),
    };
    match result {
        Ok((expr, fields)) => SearchExpressionReply::Success {
            bytes: expr.len(),
            expr,
            fields,
        },
        Err(error) => SearchExpressionReply::Error { error },
    }
}

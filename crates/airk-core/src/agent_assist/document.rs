// SPDX-License-Identifier: Apache-2.0
//! Request and response for the exact, scoped document reader.
use super::tools::{
    AgentToolError, AgentToolErrorCode, DETAIL_BYTES, LimitReached, RELATED_CONCISE_BYTES,
};
use crate::{DocumentLocation, identity::RevisionToken};
use serde::{Deserialize, Serialize};

pub use crate::tool_names::READ_DOCUMENT as TOOL;
pub const NATIVE_TOOL: &str = "airk_read_document";
pub const DOCUMENT_SCHEMA: &str = "airk.agent.document/1";
pub use crate::read_attempt::DOCUMENT_READ_BUDGET as TIME_LIMIT;

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentRequest {
    /// Exact canonical path of one indexed document.
    pub path: String,
    /// An index ID or unambiguous name within the existing scope.
    pub index: Option<String>,
    /// Exact indexed heading or heading path joined with " / ".
    pub section: Option<String>,
    /// One-based native page number.
    #[schemars(range(min = 1))]
    pub page: Option<usize>,
    /// Exact indexed worksheet name.
    pub sheet: Option<String>,
    /// A1 cell or inclusive A1 rectangle. Requires sheet.
    pub range: Option<String>,
    /// Literal phrase within this document and selection.
    pub phrase: Option<String>,
    /// Raise the reply cap from 12 KiB to 32 KiB.
    #[serde(default)]
    pub detail: bool,
    /// Opaque continuation from the previous reply. Repeat the selection.
    pub continuation: Option<String>,
}

impl DocumentRequest {
    pub fn validate(&self) -> anyhow::Result<()> {
        let bounded = |value: &str, max| {
            !value.trim().is_empty() && value.len() <= max && !value.contains('\0')
        };
        if !bounded(&self.path, 4096)
            || crate::index_catalog::relative_path(&self.path, false).is_err()
            || self.path.chars().any(char::is_control)
            || self
                .index
                .as_deref()
                .is_some_and(|value| !bounded(value, 256))
            || self
                .section
                .as_deref()
                .is_some_and(|value| !bounded(value, 512))
            || self
                .sheet
                .as_deref()
                .is_some_and(|value| !bounded(value, 256))
            || self
                .phrase
                .as_deref()
                .is_some_and(|value| !bounded(value, 512))
            || self
                .continuation
                .as_deref()
                .is_some_and(|value| !bounded(value, 256))
            || self.page == Some(0)
            || [
                self.section.is_some(),
                self.page.is_some(),
                self.sheet.is_some(),
            ]
            .into_iter()
            .filter(|present| *present)
            .count()
                > 1
            || self
                .range
                .as_deref()
                .is_some_and(|range| self.sheet.is_none() || CellRange::parse(range).is_none())
        {
            return Err(document_error(AgentToolErrorCode::InvalidInput).into());
        }
        Ok(())
    }

    pub fn max_bytes(&self) -> usize {
        if self.detail {
            DETAIL_BYTES
        } else {
            RELATED_CONCISE_BYTES
        }
    }
}

#[derive(Clone, Copy)]
pub struct CellRange {
    start: (usize, usize),
    end: (usize, usize),
}

impl CellRange {
    pub fn parse(input: &str) -> Option<Self> {
        let (start, end) = input.split_once(':').unwrap_or((input, input));
        let start = cell_address(start)?;
        let end = cell_address(end)?;
        (start.0 <= end.0 && start.1 <= end.1).then_some(Self { start, end })
    }

    pub fn contains_row(self, row: usize) -> bool {
        (self.start.0..=self.end.0).contains(&row)
    }

    pub fn contains(self, address: &str) -> bool {
        cell_address(address).is_some_and(|(row, column)| {
            (self.start.0..=self.end.0).contains(&row)
                && (self.start.1..=self.end.1).contains(&column)
        })
    }
}

fn cell_address(address: &str) -> Option<(usize, usize)> {
    let split = address.bytes().take_while(u8::is_ascii_alphabetic).count();
    if !(1..=3).contains(&split) || !(split + 1..=split + 7).contains(&address.len()) {
        return None;
    }
    let digits = &address[split..];
    if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let row = digits.parse().ok()?;
    let column = address.bytes().take(split).fold(0, |column, byte| {
        column * 26 + usize::from(byte.to_ascii_uppercase() - b'A' + 1)
    });
    (row <= 1_048_576 && column <= 16_384).then_some((row, column))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentOutcome {
    Found,
    NothingFound,
    Incomplete,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DocumentReply {
    pub schema: String,
    pub path: String,
    pub revision: RevisionToken,
    pub outcome: DocumentOutcome,
    pub locations: Vec<DocumentExcerpt>,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_reached: Option<LimitReached>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    pub indexed_detail_limited: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DocumentExcerpt {
    pub text: String,
    pub start_line: usize,
    pub end_line: usize,
    pub location: DocumentLocation,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub heading_path: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<String>,
}

pub fn document_error(code: AgentToolErrorCode) -> AgentToolError {
    use AgentToolErrorCode::*;
    let message = match code {
        InvalidInput => "Invalid document path, selector or continuation.",
        ScopeRefused => "The document read is outside the current scope.",
        IndexUnavailable => "The current document publication is unavailable.",
        OriginatingIndexRequired => "Retry with index set to the native index ID.",
        NotIndexed => "The document is not indexed in the current scope.",
        Stale => "The document or continuation is stale. Refresh the index or restart the read.",
        UnsupportedFormat => "This format has no supported indexed document extraction.",
        UseFileTools => "Use your own file tools to read this code or plain-text file.",
        SourceUnverified => "Could not verify the live document within the read budget.",
    };
    AgentToolError {
        code,
        message: message.into(),
    }
}

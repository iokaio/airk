// SPDX-License-Identifier: Apache-2.0
//! Request and response for the exact, scoped document reader.
use super::tools::{AgentToolError, AgentToolErrorCode, CONCISE_BYTES, DETAIL_BYTES, LimitReached};
use crate::{
    DocumentLocation,
    identity::{RevisionToken, Sha256Digest, framed_digest},
};
use serde::{Deserialize, Serialize};

pub use crate::tool_names::READ_DOCUMENT as TOOL;
pub const NATIVE_TOOL: &str = "airk_read_document";
pub const DOCUMENT_SCHEMA: &str = "airk.agent.document/2";
/// The rest of a continuation is its binding, then a position in the reply.
pub const CONTINUATION_PREFIX: &str = "airk-doc2:";

/// Parse the excerpt position without consulting a file or comparing its binding.
pub fn continuation_parts(token: &str) -> Option<(&str, usize, usize)> {
    let (binding, position) = token.strip_prefix(CONTINUATION_PREFIX)?.split_once(':')?;
    let (row, offset) = position.split_once(':')?;
    Some((binding, row.parse().ok()?, offset.parse().ok()?))
}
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
    /// One-based PowerPoint slide number in presentation order.
    #[schemars(range(min = 1))]
    pub slide: Option<usize>,
    /// One-based original Word paragraph number, from a Block location.
    #[schemars(range(min = 1))]
    pub block: Option<usize>,
    /// One-based original Word table number, from a TableRow location.
    #[schemars(range(min = 1))]
    pub table: Option<usize>,
    /// One-based original row number. Requires table or sheet, without range.
    #[schemars(range(min = 1))]
    pub row: Option<usize>,
    /// Exact indexed worksheet name.
    pub sheet: Option<String>,
    /// A1 cell or inclusive A1 rectangle. Requires sheet. Hidden cells are withheld.
    pub range: Option<String>,
    /// Worksheet column header. Requires sheet. Add phrase or row to choose the row.
    pub header: Option<String>,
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
            || self
                .header
                .as_deref()
                .is_some_and(|value| !bounded(value, 512) || self.sheet.is_none())
            || [self.slide, self.block, self.table, self.row].contains(&Some(0))
            || [
                self.section.is_some(),
                self.slide.is_some(),
                self.block.is_some(),
                self.table.is_some(),
                self.sheet.is_some(),
            ]
            .into_iter()
            .filter(|present| *present)
            .count()
                > 1
            || (self.row.is_some()
                && (self.range.is_some() || (self.table.is_none() && self.sheet.is_none())))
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
            CONCISE_BYTES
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

    /// The A1 spelling of a range, a single address when it holds one cell.
    pub fn describe(start: (usize, usize), end: (usize, usize)) -> String {
        let first = format!("{}{}", column_letters(start.1), start.0);
        if start == end {
            first
        } else {
            format!("{first}:{}{}", column_letters(end.1), end.0)
        }
    }

    pub fn start(self) -> (usize, usize) {
        self.start
    }

    pub fn end(self) -> (usize, usize) {
        self.end
    }

    pub fn contains_column(self, column: usize) -> bool {
        (self.start.1..=self.end.1).contains(&column)
    }

    pub fn meets_columns(self, (first, last): (usize, usize)) -> bool {
        self.start.1 <= last && first <= self.end.1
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

/// Spell a one-based worksheet column as its letters.
pub fn column_letters(mut column: usize) -> String {
    let mut letters = Vec::new();
    while column > 0 {
        column -= 1;
        letters.push(char::from(b'A' + (column % 26) as u8));
        column /= 26;
    }
    letters.iter().rev().collect()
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

#[derive(Clone, Copy, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentOutcome {
    Found,
    NothingFound,
    /// The selection names more than one cell. `candidates` lists them, without text.
    Ambiguous,
    Incomplete,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DocumentReply {
    /// Always `DOCUMENT_SCHEMA`. Decoding refuses a reply of any other version.
    #[serde(deserialize_with = "current_schema")]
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
    /// Ranges to choose from after an ambiguous header read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<CellCandidate>,
    /// The reply left out hidden cells of the requested range, or the text of a
    /// hidden header.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden_cells_omitted: bool,
    /// Selected slides, worksheet rows and cells whose content the reply cannot supply.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable: Vec<UnavailableContent>,
    /// Present when indexed content may be out of date because the file was in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staleness: Option<crate::in_use_files::ContentStaleness>,
}

fn is_false(value: &bool) -> bool {
    !value
}

fn current_schema<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<String, D::Error> {
    let schema = String::deserialize(reader)?;
    if schema == DOCUMENT_SCHEMA {
        Ok(schema)
    } else {
        Err(serde::de::Error::custom("unsupported document reply"))
    }
}

/// Tie a continuation to the index selector a caller sent, as sent, for a router
/// that resolves the selector and forwards the read without it. The same selector
/// restores the original token. Any other selector leaves a binding that no read
/// accepts. `None` means the token is malformed.
pub fn seal_continuation(token: &str, index: Option<&str>) -> Option<String> {
    let (binding, position) = token.strip_prefix(CONTINUATION_PREFIX)?.split_once(':')?;
    let mut sealed = *binding.parse::<Sha256Digest>().ok()?.as_bytes();
    if let Some(index) = index {
        let selector = framed_digest(b"airk.agent.document.index/1", &[index.as_bytes()]);
        for (byte, mask) in sealed.iter_mut().zip(selector.as_bytes()) {
            *byte ^= mask;
        }
    }
    let sealed = Sha256Digest::from_bytes(sealed);
    Some(format!("{CONTINUATION_PREFIX}{sealed}:{position}"))
}

/// Column labels compare without case or repeated whitespace.
pub fn normalized_header(header: &str) -> String {
    header
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// One exact range that a header read could mean. It carries no cell text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CellCandidate {
    pub sheet: String,
    pub range: String,
    pub header: String,
    pub header_cell: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(remote = "Self")]
pub struct UnavailableContent {
    pub location: DocumentLocation,
    /// The one cell of a worksheet row that the entry is about. Without it the entry
    /// is about the whole location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<String>,
    pub content: Vec<UnavailableKind>,
}

impl Serialize for UnavailableContent {
    fn serialize<S: serde::Serializer>(&self, writer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, writer)
    }
}

/// An entry whose cell lies outside its own sheet row does not decode.
impl<'de> Deserialize<'de> for UnavailableContent {
    fn deserialize<D: serde::Deserializer<'de>>(reader: D) -> Result<Self, D::Error> {
        let entry = Self::deserialize(reader)?;
        if let Some(cell) = &entry.cell {
            let row = match &entry.location {
                DocumentLocation::WorksheetRow { row, .. } => Some(*row),
                _ => None,
            };
            if row.is_none() || cell_address(cell).map(|(row, _)| row) != row {
                return Err(serde::de::Error::custom(
                    "unavailable cell is not in its row",
                ));
            }
        }
        Ok(entry)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum UnavailableKind {
    Notes,
    Chart,
    ImageText,
    /// No header can be shown for this worksheet row: none labels it, or the
    /// workbook hides the one that does.
    Header,
    /// The index did not keep every cell of this worksheet row.
    Cells,
    /// The index left out this worksheet cell's formula, because it repeats the text
    /// of a hidden header or could not be checked for one. The cell's own text is still
    /// the result the workbook last stored.
    Formula,
}

impl UnavailableKind {
    /// The fact kind that records slide content an extractor saw and left out.
    pub const FACT: &'static str = "unavailable_content";

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Notes => "notes",
            Self::Chart => "chart",
            Self::ImageText => "image_text",
            Self::Header => "header",
            Self::Cells => "cells",
            Self::Formula => "formula",
        }
    }

    /// Read the name of an `unavailable_content` fact.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Notes, Self::Chart, Self::ImageText]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

/// The column label of a worksheet cell, its own address and how it was chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CellHeader {
    pub text: String,
    pub cell: String,
    pub basis: String,
}

/// Stored formula text. The row text is the cached result only when `cached` is true.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CellFormula {
    pub text: String,
    pub cached: bool,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DocumentExcerpt {
    pub text: String,
    pub start_line: usize,
    pub end_line: usize,
    pub location: DocumentLocation,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heading_path: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<CellHeader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<CellFormula>,
    /// First and last original Word paragraph numbers inside a table row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<[usize; 2]>,
    /// The workbook hides this cell or part of this row. Never set by a range read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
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
        SourceMissing => "The source is no longer at its indexed path. Refresh the index.",
        UnsupportedFormat => "This format has no supported indexed document extraction.",
        UseFileTools => "Use your own file tools to read this code or plain-text file.",
        SourceUnverified => "Could not verify the live document within the read budget.",
    };
    AgentToolError {
        code,
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn reply(schema: &str) -> Value {
        json!({
            "schema": schema,
            "path": "payments/requirements.xlsx",
            "revision": format!("airk-r1:{}:1:{}", "01".repeat(16), "02".repeat(32)),
            "outcome": "nothing_found",
            "locations": [],
            "truncated": false,
            "indexed_detail_limited": false,
        })
    }

    #[test]
    fn a_document_reply_decodes_only_the_current_schema() {
        let current: DocumentReply =
            serde_json::from_value(reply("airk.agent.document/2")).expect("version 2");
        assert!(current.candidates.is_empty() && current.unavailable.is_empty());
        assert!(!current.hidden_cells_omitted && current.continuation.is_none());
        for other in ["airk.agent.document/1", "airk.agent.document/3", ""] {
            assert!(
                serde_json::from_value::<DocumentReply>(reply(other)).is_err(),
                "{other}"
            );
        }
        let mut unversioned = reply("airk.agent.document/2");
        unversioned.as_object_mut().unwrap().remove("schema");
        assert!(serde_json::from_value::<DocumentReply>(unversioned).is_err());
    }

    #[test]
    fn a_candidate_always_names_its_header() {
        let candidate = json!({
            "sheet": "Payouts", "range": "C3", "header": "Limit", "header_cell": "C1",
        });
        assert!(serde_json::from_value::<CellCandidate>(candidate.clone()).is_ok());
        for required in ["header", "header_cell"] {
            let mut partial = candidate.clone();
            partial.as_object_mut().unwrap().remove(required);
            assert!(
                serde_json::from_value::<CellCandidate>(partial).is_err(),
                "{required}"
            );
        }
    }

    #[test]
    fn an_unavailable_cell_belongs_to_the_row_of_its_entry() {
        let entry = |location: Value, cell: Option<&str>| {
            let mut entry = json!({"location": location, "content": ["formula"]});
            if let Some(cell) = cell {
                entry["cell"] = json!(cell);
            }
            entry
        };
        let row = json!({"WorksheetRow": {"sheet": "Plan", "row": 2}});
        for valid in [entry(row.clone(), Some("C2")), entry(row.clone(), None)] {
            let decoded: UnavailableContent = serde_json::from_value(valid.clone()).expect("entry");
            assert_eq!(serde_json::to_value(decoded).expect("json"), valid);
        }
        for refused in [
            entry(row.clone(), Some("C3")),
            entry(row.clone(), Some("C2:D2")),
            entry(row, Some("2")),
            entry(json!({"Slide": {"number": 2}}), Some("C2")),
        ] {
            assert!(
                serde_json::from_value::<UnavailableContent>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn only_the_selector_that_sealed_a_continuation_restores_it() {
        let token = format!("airk-doc2:{}:12:34", "5a".repeat(32));
        let sent = seal_continuation(&token, Some("Payments")).expect("sealed");
        assert_ne!(sent, token);
        assert!(sent.starts_with("airk-doc2:") && sent.ends_with(":12:34"));
        assert_eq!(sent.len(), token.len());
        assert_eq!(
            seal_continuation(&sent, Some("Payments")).as_deref(),
            Some(token.as_str())
        );
        for other in [None, Some("payments"), Some("Payments "), Some("idx_01")] {
            assert_ne!(
                seal_continuation(&sent, other).as_deref(),
                Some(token.as_str()),
                "{other:?}"
            );
        }
        // A read without a selector keeps the reader's own token.
        assert_eq!(
            seal_continuation(&token, None).as_deref(),
            Some(token.as_str())
        );
        for malformed in ["", "airk-doc2:", "airk-doc2:5a:1:2", "airk-doc1:x:1:2"] {
            assert!(seal_continuation(malformed, Some("Payments")).is_none());
        }
    }
}

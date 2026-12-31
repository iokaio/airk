// SPDX-License-Identifier: Apache-2.0
//! The one typed evidence read on the protected native pipe.
//!
//! A request names a base, narrows it with locations, and carries one tagged
//! operation. The service resolves access, the selection and the publications
//! before any discovery, applies one compiled predicate and one ranking, and
//! answers with one `ReadStatus`. Every type is closed. An adapter that keeps
//! an older tool shape only translates into this request.
//!
//! Canonical encoding: the operation inputs write an absent value as `null`
//! and fill service defaults before they are digested, so an omitted default
//! and the same explicit value encode equally. S0 types keep their own form.
use crate::{
    agent_assist::{
        document::{DocumentReply, DocumentRequest},
        tools::MAX_QUERY_BYTES,
    },
    change_map::{
        ChangeMapReply, ChangeMapRequest,
        member::{MemberMap, MemberMapAsk},
    },
    evidence_reference::{
        EvidenceReference, InvalidReference, PublishedPlace, VerifyInput, VerifyOutput, belongs,
    },
    evidence_report::{ContentStaleness, CoverageGap, EvidenceCitation, ReadStatus},
    group_review::RuleReview,
    identity::{RevisionToken, Sha256Digest, framed_digest},
    index_catalog::{IndexId, SourceRootId, label},
    index_freshness::{FolderFreshness, RefreshAttempt},
    location_selection::{Location, LocationRequest},
    location_tree::{RequestedLimits, TreeRoot},
    project_profile::{CitedSource, MemberOverview, MemberProfile, ProfileReply, ProfileRequest},
    read_attempt::ReadAttemptBudget,
    read_continuation::{self, ReadLimits},
    read_scope::{EvidenceBase, MemberPublication, ReadAudience},
    result_page::{
        EvidenceKind, HitKind, MAX_PAGE, MatchMode, ResultCategory, ResultFilters, ResultOrder,
        ResultTotal, SEARCH_PAGE,
    },
    scoped_reads::MemberSelection,
    verification::SourceCheckState,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::{fmt, time::Duration};

/// The version names a page token binds for each operation.
pub const SEARCH_VERSION: &str = "airk.agent.find/2";
/// One member's ranking: BM25 (k1 1.2, b 0.75) whose chunk count, term chunk
/// counts and average length come from the member's eligible evidence only.
pub const RANKING_VERSION: &str = "airk.rank.selected-evidence/1";
/// Members merge by equal-weight reciprocal rank, `1/(61 + rank)`.
pub const FUSION_VERSION: &str = "airk.rank-fusion.rrf-equal/1";
/// What a search sequence depends on, sorted as the state digest needs it.
pub const SEARCH_VERSIONS: &[&str] = &[SEARCH_VERSION, FUSION_VERSION, RANKING_VERSION];

/// The deepest position a search sequence offers. Provisional: measured and
/// reported as a service limit (`depth_limit` beyond it).
pub const MAX_DEPTH: u32 = 512;

/// The native allowance of each operation, before the 10 seconds of delivery
/// that the response budget adds.
pub const SEARCH_ALLOWANCE: Duration = Duration::from_secs(125);
pub const READ_ALLOWANCE: Duration = Duration::from_secs(5);
pub const OVERVIEW_ALLOWANCE: Duration = Duration::from_secs(125);
pub const MAP_ALLOWANCE: Duration = Duration::from_secs(125);
pub const VERIFY_ALLOWANCE: Duration = Duration::from_secs(65);
pub const DELIVERY_ALLOWANCE: Duration = Duration::from_secs(10);

/// Defaults and ceilings of `limits`, per operation.
pub const SEARCH_TIME_MS: u64 = 120_000;
pub const READ_TIME_MS: u64 = 5_000;
pub const OVERVIEW_TIME_MS: u64 = 120_000;
pub const MAP_TIME_MS: u64 = 120_000;
pub const VERIFY_TIME_MS: u64 = 60_000;
pub const DEFAULT_REPLY_BYTES: u64 = 256 * 1024;
pub const MIN_REPLY_BYTES: u64 = 16 * 1024;
pub const MAX_REPLY_BYTES: u64 = 1024 * 1024;

/// One read on the protected pipe. `read_attempt` is the absolute deadline of
/// this call and no part of the request identity.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceReadRequest {
    pub base: EvidenceBase,
    /// Absent means the whole base.
    #[serde(default)]
    pub locations: LocationRequest,
    pub operation: EvidenceOperation,
    #[serde(default)]
    pub limits: RequestedLimits,
    /// The page token of the sequence, or T10's `airk-doc2` token for `read`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ReadContext>,
    /// The refresh that finished just before this first page of a search or a
    /// map: one job for
    /// each folder of the base, in ascending `index_id` order. It dates the
    /// reply for 60 seconds after its last job ended.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refresh: Vec<FolderRefresh>,
    pub usage_client: crate::usage::ClientFamily,
    pub read_attempt: ReadAttemptBudget,
}

/// One folder's finished refresh, as its job record states it. It names a
/// proof and carries none: the folder's worker looks the proof up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FolderRefresh {
    pub index_id: IndexId,
    pub job_id: Sha256Digest,
    pub attempt: u32,
    /// The revision that the job succeeded with.
    pub publication: RevisionToken,
}

/// The operation and its complete input, tagged beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(
    tag = "op",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum EvidenceOperation {
    Search(SearchInput),
    Read(ReadInput),
    Overview(ProfileRequest),
    Map(ChangeMapRequest),
    Verify(VerifyInput),
}

impl EvidenceOperation {
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Search(_) => "search",
            Self::Read(_) => "read",
            Self::Overview(_) => "overview",
            Self::Map(_) => "map",
            Self::Verify(_) => "verify",
        }
    }

    /// The tool name whose read budget this operation keeps: 5 seconds for a
    /// document, and the ordinary ceiling for a search or an overview.
    pub const fn tool(&self) -> &'static str {
        match self {
            Self::Search(_) => "search",
            Self::Read(_) => crate::tool_names::READ_DOCUMENT,
            Self::Overview(_) => "overview",
            Self::Map(_) => "map",
            Self::Verify(_) => "verify",
        }
    }

    pub const fn allowance(&self) -> Duration {
        match self {
            Self::Search(_) => SEARCH_ALLOWANCE,
            Self::Read(_) => READ_ALLOWANCE,
            Self::Overview(_) => OVERVIEW_ALLOWANCE,
            Self::Map(_) => MAP_ALLOWANCE,
            Self::Verify(_) => VERIFY_ALLOWANCE,
        }
    }

    /// The service's limits for this operation. An absent value takes the
    /// default, and one above the ceiling is refused.
    pub fn settle(&self, limits: RequestedLimits) -> Result<ReadLimits, EvidenceRefused> {
        let ceiling = match self {
            Self::Search(_) => SEARCH_TIME_MS,
            Self::Read(_) => READ_TIME_MS,
            Self::Overview(_) => OVERVIEW_TIME_MS,
            Self::Map(_) => MAP_TIME_MS,
            Self::Verify(_) => VERIFY_TIME_MS,
        };
        let limits = ReadLimits {
            time_ms: limits.time_ms.unwrap_or(ceiling),
            max_bytes: limits.max_bytes.unwrap_or(DEFAULT_REPLY_BYTES),
        };
        if !(1..=ceiling).contains(&limits.time_ms)
            || !(MIN_REPLY_BYTES..=MAX_REPLY_BYTES).contains(&limits.max_bytes)
        {
            return Err(EvidenceRefused::InvalidArguments);
        }
        Ok(limits)
    }
}

/// Search, `airk.agent.find/2`. Every field that changes the answer is here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchInput {
    #[serde(deserialize_with = "query")]
    pub query: String,
    #[serde(default, rename = "match")]
    pub match_mode: MatchMode,
    #[serde(default)]
    pub kind: Option<HitKind>,
    #[serde(default)]
    pub filters: ResultFilters,
    #[serde(default)]
    pub order: ResultOrder,
    #[serde(default = "search_page", deserialize_with = "page")]
    pub limit: u32,
    #[serde(default)]
    pub detail: bool,
}

impl SearchInput {
    /// Refuse a query with more distinct terms than one lookup may hold. It
    /// needs only the text, so both the service and a worker ask it before
    /// anything else.
    pub fn check_terms(&self) -> Result<(), EvidenceRefused> {
        check_query_terms(&self.query)
    }
}

pub(crate) fn check_query_terms(query: &str) -> Result<(), EvidenceRefused> {
    if crate::lexical::terms(query).len() > crate::lexical::MAX_QUERY_TERMS {
        return Err(EvidenceRefused::InvalidArguments);
    }
    Ok(())
}

fn search_page() -> u32 {
    SEARCH_PAGE as u32
}

fn query<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let query = String::deserialize(deserializer)?;
    validate_query_text(&query).map_err(D::Error::custom)?;
    Ok(query)
}

pub(crate) fn validate_query_text(query: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !query.trim().is_empty()
            && query.len() <= MAX_QUERY_BYTES
            && !query.chars().any(char::is_control),
        "a query is 1 to {MAX_QUERY_BYTES} bytes of text"
    );
    Ok(())
}

fn page<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let limit = u32::deserialize(deserializer)?;
    if !(1..=MAX_PAGE as u32).contains(&limit) {
        return Err(D::Error::custom(format!("limit must be 1 to {MAX_PAGE}")));
    }
    Ok(limit)
}

/// Read one indexed file: a text file by its lines, or a document with T10's
/// selectors. Exactly one of `path` and `ref` names it. A reference already
/// names its folder and its passage, so it stands without any other selector.
/// `folder` qualifies a path when more than one member of the base could hold
/// it. A document's excerpt token travels in the request's
/// `continuation`; a code read has none and asks for its next lines instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadInput {
    #[serde(default, deserialize_with = "folder")]
    pub folder: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    /// A reference that an earlier reply gave beside a citation. The cited
    /// passage is read only while the indexed file has the cited content.
    #[serde(default, rename = "ref")]
    pub reference: Option<String>,
    /// The outline of the file: its definitions, or its headings, slides,
    /// tables and sheets. It has pages and stands without any other selector.
    #[serde(default)]
    pub outline: bool,
    /// The lines of a code file, or of a document that is stored and cited by
    /// lines. Absent reads a code file from line 1. Refused together
    /// with a document selector.
    #[serde(default)]
    pub lines: Option<LineSpan>,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub slide: Option<usize>,
    #[serde(default)]
    pub block: Option<usize>,
    #[serde(default)]
    pub table: Option<usize>,
    #[serde(default)]
    pub row: Option<usize>,
    #[serde(default)]
    pub sheet: Option<String>,
    #[serde(default)]
    pub range: Option<String>,
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub phrase: Option<String>,
    #[serde(default)]
    pub detail: bool,
}

fn folder<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let name = Option::<String>::deserialize(deserializer)?;
    if let Some(name) = &name {
        label(name).map_err(D::Error::custom)?;
    }
    Ok(name)
}

impl ReadInput {
    /// T10's request for the member that holds `path`, which is the
    /// published spelling in that member. `continuation` is the excerpt token.
    pub fn document(&self, path: String, continuation: Option<String>) -> DocumentRequest {
        DocumentRequest {
            path,
            index: None,
            section: self.section.clone(),
            slide: self.slide,
            block: self.block,
            table: self.table,
            row: self.row,
            sheet: self.sheet.clone(),
            range: self.range.clone(),
            header: self.header.clone(),
            phrase: self.phrase.clone(),
            detail: self.detail,
            continuation,
        }
    }

    /// Whether any T10 document selector is present.
    pub fn selects_document(&self) -> bool {
        self.section.is_some()
            || self.slide.is_some()
            || self.block.is_some()
            || self.table.is_some()
            || self.row.is_some()
            || self.sheet.is_some()
            || self.range.is_some()
            || self.header.is_some()
            || self.phrase.is_some()
    }

    pub fn validate(&self) -> Result<()> {
        let passage = self.lines.is_some() || self.selects_document();
        ensure!(
            self.path.is_some() != self.reference.is_some()
                && !(self.outline && (passage || self.detail)),
            EvidenceRefused::InvalidArguments
        );
        if let Some(reference) = &self.reference {
            ensure!(
                self.folder.is_none() && !passage && !self.outline,
                EvidenceRefused::InvalidArguments
            );
            EvidenceReference::parse(reference).map_err(EvidenceRefused::from)?;
            return Ok(());
        }
        let path = self.path.clone().unwrap_or_default();
        ensure!(path != ".", EvidenceRefused::InvalidArguments);
        if let Some(lines) = &self.lines {
            ensure!(
                !self.selects_document() && lines.validate(),
                EvidenceRefused::InvalidArguments
            );
        }
        self.document(path, None).validate()
    }
}

/// The most lines one code read returns.
pub const MAX_READ_LINES: usize = 2_000;
/// The lines a code read returns when it names none.
pub const DEFAULT_READ_LINES: usize = 200;

/// Lines of a text file, counted from one, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineSpan {
    pub start: usize,
    pub end: usize,
}

impl LineSpan {
    /// `START:END` with `1 <= START <= END`, in plain digits.
    pub fn written(value: &str) -> Option<Self> {
        let number = |text: &str| {
            text.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| text.parse().ok())
                .flatten()
        };
        let (start, end) = value.split_once(':')?;
        let (start, end) = (number(start)?, number(end)?);
        (1 <= start && start <= end).then_some(Self { start, end })
    }

    pub fn validate(&self) -> bool {
        self.start >= 1 && self.start <= self.end && self.end - self.start < MAX_READ_LINES
    }
}

/// The output of `read`: one code span, one T10 document reply or one page of
/// an outline.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReadOutput {
    Code(Box<CodeRead>),
    Document(#[serde(deserialize_with = "closed_document")] Box<DocumentReply>),
    Outline(Box<OutlineRead>),
}

/// A document reply with nothing this version does not know, at any depth.
/// Ordinary document callers decode [`DocumentReply`] itself, which ignores
/// unknown fields.
fn closed_document<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Box<DocumentReply>, D::Error> {
    let written = serde_json::Value::deserialize(deserializer)?;
    let reply = Box::<DocumentReply>::deserialize(&written).map_err(D::Error::custom)?;
    if serde_json::to_value(&reply).map_err(D::Error::custom)? != written {
        return Err(D::Error::custom("unsupported document reply field"));
    }
    Ok(reply)
}

/// Lines of one indexed text file, from the publication the read pinned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeRead {
    /// The file and its indexed spelling.
    pub at: Location,
    pub path: String,
    pub language: String,
    /// The delivered lines. `end` is below the requested end when the file
    /// ends earlier or the reply's byte limit cut the span.
    pub lines: LineSpan,
    /// Lines the indexed file has.
    pub total_lines: usize,
    /// The requested span was cut at the byte limit; ask again from
    /// `lines.end + 1`.
    pub truncated: bool,
    pub text: String,
    /// The live source check of this file.
    pub verification: SourceCheckState,
    /// The delivered span as one citation.
    pub citation: EvidenceCitation,
    /// The reference to `citation`.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Present when indexed content may be out of date because the file was in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staleness: Option<ContentStaleness>,
}

/// The producer of an outline's entries and their order. A page token binds it.
pub const OUTLINE_VERSION: &str = "airk.evidence.outline/1";
/// Entries of one outline page.
pub const OUTLINE_PAGE: u32 = 100;
/// The longest outline that the pages reach. A longer one is cut there.
pub const MAX_OUTLINE_ENTRIES: u32 = 8_192;

/// One page of the outline of an indexed file, in the order of the file. A
/// file without definitions, headings or other parts has an empty outline,
/// which is a success.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineRead {
    pub at: Location,
    /// The indexed spelling.
    pub path: String,
    pub language: String,
    pub revision: RevisionToken,
    pub content_hash: Sha256Digest,
    pub entries: Vec<OutlineEntry>,
    /// Entries of the whole outline.
    pub total: ResultTotal,
    /// The live source check of this file.
    pub verification: SourceCheckState,
    /// Present when indexed content may be out of date because the file was in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staleness: Option<ContentStaleness>,
}

/// One definition of a code file, or one heading, slide, table or worksheet
/// of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineEntry {
    /// How deep the entry lies in the outline, from 0.
    pub level: u32,
    /// The parser's kind of a definition, or `heading`, `slide`, `table` or
    /// `sheet`.
    pub kind: String,
    /// The name as indexed. It is text of the file.
    pub name: String,
    pub citation: EvidenceCitation,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

/// The bindings a later page or batch line sends back unchanged. It grants
/// nothing, and it names only members the caller may know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadContext {
    pub scope: Sha256Digest,
    pub publications: Vec<MemberPublication>,
}

impl ReadContext {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.publications.len() <= crate::index_catalog::MAX_SELECTION
                && self
                    .publications
                    .windows(2)
                    .all(|pair| pair[0].index_id < pair[1].index_id),
            EvidenceRefused::InvalidArguments
        );
        Ok(())
    }

    /// The state digest of a sequence read in this context. `versions` names
    /// the evidence, ranking and rules the operation used, sorted:
    /// [`SEARCH_VERSIONS`] for a search, and for an overview the versions of
    /// its rules, which the kernel owns.
    pub fn state(&self, versions: &[&str]) -> Result<Sha256Digest> {
        read_continuation::state_digest(&self.scope, &self.publications, versions)
    }
}

/// One complete answer.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceReadReply {
    #[serde(deserialize_with = "crate::evidence_report::evidence_status")]
    pub status: ReadStatus,
    #[serde(deserialize_with = "referenced")]
    pub result: EvidenceResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    pub context: ReadContext,
}

/// The output of the same operation that was requested.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(
    tag = "op",
    content = "output",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum EvidenceResult {
    Search(SearchOutput),
    Read(Box<ReadOutput>),
    Overview(Box<ProfileReply>),
    Map(Box<ChangeMapReply>),
    Verify(Box<VerifyOutput>),
}

/// Every reference in a reply belongs to the citation beside it. A map and an
/// answer to `verify` check their own.
fn referenced<'de, D: Deserializer<'de>>(deserializer: D) -> Result<EvidenceResult, D::Error> {
    let result = EvidenceResult::deserialize(deserializer)?;
    let holds = match &result {
        EvidenceResult::Search(found) => found
            .results
            .iter()
            .all(|row| belongs(row.reference.as_deref(), row.citation.as_ref())),
        EvidenceResult::Read(read) => match read.as_ref() {
            ReadOutput::Code(code) => belongs(code.reference.as_deref(), Some(&code.citation)),
            ReadOutput::Document(_) => true,
            ReadOutput::Outline(outline) => outline
                .entries
                .iter()
                .all(|entry| belongs(entry.reference.as_deref(), Some(&entry.citation))),
        },
        EvidenceResult::Overview(_) | EvidenceResult::Map(_) => true,
        EvidenceResult::Verify(answer) => answer.validate().is_ok(),
    };
    holds
        .then_some(result)
        .ok_or_else(|| D::Error::custom("a reference does not belong to its citation"))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchOutput {
    pub results: Vec<SearchResult>,
    pub total: ResultTotal,
    /// Present when the filters hid matches that the selection holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filtered: Option<FilterNotice>,
    /// The state of each file of these results at delivery, in location order.
    pub verification: Vec<CitedSource>,
}

/// What the filters of this query left out of the selection's matches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilterNotice {
    /// Every match was filtered out. An empty result is still a success.
    pub hid_every_match: bool,
    /// Categories of matches that the filters hid and that often hold
    /// requirements or checks: `tests` and `documents`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<ResultCategory>,
}

/// The enclosing definition of a match.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnclosingDefinition {
    pub name: String,
    pub start_line: u32,
    pub end_line: u32,
    /// With `detail`: the parser's kind of the definition, as `find/1` gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_kind: Option<String>,
    /// With `detail`: the indexed signature, when the parser recorded one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// One result of a search. A citation exists only when the native locator is
/// exact, so a whole-file hit has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchResult {
    /// The file.
    pub at: Location,
    /// The indexed spelling, which a caller can paste back.
    pub path: String,
    pub revision: RevisionToken,
    pub content_hash: Sha256Digest,
    pub category: ResultCategory,
    pub hit: HitKind,
    /// The matched line or name. Bounded, and never a whole passage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<EnclosingDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation: Option<EvidenceCitation>,
    /// The reference to `citation`.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Present when indexed content may be out of date because the file was in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staleness: Option<ContentStaleness>,
}

/// One original locator as an order: the kind of locator, then its ordinals
/// as numbers (so slide 2 precedes slide 10), then any named part. A row with
/// no locator is `None`, which sorts first in its file.
pub type LocatorKey = (u8, Vec<usize>, String);

pub fn locator_key(location: &crate::DocumentLocation) -> LocatorKey {
    use crate::DocumentLocation::*;
    match location {
        Lines { start, end } => (0, vec![*start, *end], String::new()),
        Block { number } => (1, vec![*number], String::new()),
        Slide { number } => (3, vec![*number], String::new()),
        TableRow { table, row } => (4, vec![*table, *row], String::new()),
        WorksheetRow { sheet, row } => (5, vec![*row], sheet.clone()),
        Mapped { region } => (
            6,
            Vec::new(),
            serde_json::to_string(region).unwrap_or_default(),
        ),
    }
}

/// What an order compares before relevance. `Path` compares the root, the
/// path by component and the locator; the others compare one rank.
pub type OrderKey<'a> = (u8, Option<(SourceRootId, Vec<&'a str>, Option<LocatorKey>)>);

/// The key of one result in `order`. A member orders its rows by this key
/// before it builds them, so it has the same meaning for a row and a result.
/// Tests are code, so both come first with `code_first`.
pub fn order_key<'a>(
    order: ResultOrder,
    category: ResultCategory,
    root: SourceRootId,
    path: &'a str,
    locator: impl FnOnce() -> Option<LocatorKey>,
) -> OrderKey<'a> {
    let first = |leads: bool| (u8::from(!leads), None);
    match order {
        ResultOrder::Best => (0, None),
        ResultOrder::CodeFirst => first(matches!(
            category,
            ResultCategory::Code | ResultCategory::Tests
        )),
        ResultOrder::DocumentsFirst => first(category == ResultCategory::Documents),
        ResultOrder::Category => (category as u8, None),
        ResultOrder::Path => (0, Some((root, path.split('/').collect(), locator()))),
    }
}

/// What ties continue by after relevance: index, root, path, the complete
/// original locator (a row with none first) and the cited cells. Within one
/// member, one row exists per key, so this is a total order of evidence.
pub type TieKey<'a> = (
    IndexId,
    SourceRootId,
    Vec<&'a str>,
    Option<LocatorKey>,
    Option<&'a str>,
);

impl SearchResult {
    /// The complete original locator of an exact citation.
    pub fn locator(&self) -> Option<LocatorKey> {
        self.citation
            .as_ref()
            .map(|citation| locator_key(&citation.location))
    }

    pub fn order_key(&self, order: ResultOrder) -> OrderKey<'_> {
        order_key(
            order,
            self.category,
            self.at.source_root_id,
            &self.at.path,
            || self.locator(),
        )
    }

    pub fn tie_key(&self) -> TieKey<'_> {
        (
            self.at.index_id,
            self.at.source_root_id,
            self.at.path.split('/').collect(),
            self.locator(),
            self.citation
                .as_ref()
                .and_then(|citation| citation.cells.as_deref()),
        )
    }
}

/// A refused or failed read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceReadError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<ErrorDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ReadContext>,
}

/// At most this many candidate names in one refusal.
pub const MAX_CANDIDATES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ErrorDetails {
    /// Authorized names that could hold an unqualified path.
    Candidates { names: Vec<String> },
    /// The rules of a group that need review.
    Rules { rules: Vec<RuleReview> },
    /// What changed since the read context was issued.
    Changed { what: ChangedBinding },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangedBinding {
    Scope,
    Publication,
}

/// Every refusal the executor decides itself. Service codes such as
/// `registry_busy` and `catalog_admission_pending` keep their own forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceRefused {
    LocationMalformed,
    InvalidArguments,
    ScopeRequired,
    ScopeNameUnknown,
    ScopeNameAmbiguous,
    LocationFolderRequired,
    LocationNotFound,
    /// The place is in a folder that AIRK left out because the index was over
    /// a size limit. Only a reader of the whole folder is told.
    LeftOutForSize,
    RepositoryNotFound,
    RepositoryUnresolved,
    SelectionEmpty,
    SelectionTooLarge,
    GroupReviewRequired,
    RecipeFilterUnsupported,
    ContinuationInvalid,
    ContinuationMismatch,
    StaleContinuation,
    ReadContextChanged,
    /// Not even one member's status fits the 4,096 bytes of a briefing.
    BriefScopeTooLarge,
    ScopedReadUnavailable,
    /// The call's `read_attempt` deadline passed before the read could
    /// start or deliver. The same request may be sent again with a new
    /// attempt.
    ReadAttemptExpired,
    /// The reference is too long, damaged, incomplete or of another version.
    /// Its text alone decides that.
    ReferenceInvalid,
    /// The indexed file no longer has the content that the reference names.
    ReferenceChanged,
    /// The reference names nothing inside this selection.
    ReferenceNotFound,
}

impl From<InvalidReference> for EvidenceRefused {
    fn from(_: InvalidReference) -> Self {
        Self::ReferenceInvalid
    }
}

impl EvidenceRefused {
    pub const fn code(self) -> &'static str {
        match self {
            Self::LocationMalformed => "location_malformed",
            Self::InvalidArguments => "invalid_arguments",
            Self::ScopeRequired => "scope_required",
            Self::ScopeNameUnknown => "scope_name_unknown",
            Self::ScopeNameAmbiguous => "scope_name_ambiguous",
            Self::LocationFolderRequired => "location_folder_required",
            Self::LocationNotFound => "location_not_found",
            Self::LeftOutForSize => "left_out_for_size",
            Self::RepositoryNotFound => "repository_not_found",
            Self::RepositoryUnresolved => "repository_unresolved",
            Self::SelectionEmpty => "selection_empty",
            // The existing code for a scope above the read bound.
            Self::SelectionTooLarge => "agent_scope_too_large",
            Self::GroupReviewRequired => "group_review_required",
            Self::RecipeFilterUnsupported => "recipe_filter_unsupported",
            Self::ContinuationInvalid => "continuation_invalid",
            Self::ContinuationMismatch => "continuation_mismatch",
            Self::StaleContinuation => "stale_continuation",
            Self::ReadContextChanged => "read_context_changed",
            Self::BriefScopeTooLarge => "brief_scope_too_large",
            Self::ScopedReadUnavailable => "scoped_read_unavailable",
            Self::ReadAttemptExpired => "read_attempt_expired",
            Self::ReferenceInvalid => "reference_invalid",
            Self::ReferenceChanged => "reference_changed",
            Self::ReferenceNotFound => "reference_not_found",
        }
    }

    /// The code an agent receives: everything the service decides becomes the
    /// one scope refusal, so a hidden path and a missing one look alike.
    pub const fn for_agent(self) -> Self {
        match self {
            Self::LocationMalformed | Self::InvalidArguments | Self::RecipeFilterUnsupported => {
                self
            }
            Self::ContinuationInvalid | Self::ContinuationMismatch | Self::StaleContinuation => {
                self
            }
            // The size of what the agent asked for, which it may know.
            Self::BriefScopeTooLarge => self,
            Self::ReadContextChanged | Self::ReadAttemptExpired => self,
            // The member says so only to a reader of the whole folder.
            Self::LeftOutForSize => self,
            // The text the agent sent, and a file that it may read.
            Self::ReferenceInvalid | Self::ReferenceChanged => self,
            _ => Self::ScopedReadUnavailable,
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        ALL.iter().copied().find(|refused| refused.code() == code)
    }

    /// Only an expired attempt is worth sending again unchanged; every other
    /// refusal needs a different request or state.
    pub const fn retryable(self) -> bool {
        matches!(self, Self::ReadAttemptExpired)
    }

    pub fn error(self) -> EvidenceReadError {
        EvidenceReadError {
            code: self.code().into(),
            message: self.to_string(),
            retryable: self.retryable(),
            retry_after_ms: None,
            details: None,
            context: None,
        }
    }
}

const ALL: [EvidenceRefused; 24] = [
    EvidenceRefused::LocationMalformed,
    EvidenceRefused::InvalidArguments,
    EvidenceRefused::ScopeRequired,
    EvidenceRefused::ScopeNameUnknown,
    EvidenceRefused::ScopeNameAmbiguous,
    EvidenceRefused::LocationFolderRequired,
    EvidenceRefused::LocationNotFound,
    EvidenceRefused::LeftOutForSize,
    EvidenceRefused::RepositoryNotFound,
    EvidenceRefused::RepositoryUnresolved,
    EvidenceRefused::SelectionEmpty,
    EvidenceRefused::SelectionTooLarge,
    EvidenceRefused::GroupReviewRequired,
    EvidenceRefused::RecipeFilterUnsupported,
    EvidenceRefused::ContinuationInvalid,
    EvidenceRefused::ContinuationMismatch,
    EvidenceRefused::StaleContinuation,
    EvidenceRefused::ReadContextChanged,
    EvidenceRefused::BriefScopeTooLarge,
    EvidenceRefused::ScopedReadUnavailable,
    EvidenceRefused::ReadAttemptExpired,
    EvidenceRefused::ReferenceInvalid,
    EvidenceRefused::ReferenceChanged,
    EvidenceRefused::ReferenceNotFound,
];

impl fmt::Display for EvidenceRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LocationMalformed => "the locations of this request cannot be read",
            Self::InvalidArguments => "the operation input or its limits are invalid",
            Self::ScopeRequired => "name a folder or group, or save a default for this workspace",
            Self::ScopeNameUnknown => "no folder or group has this name",
            Self::ScopeNameAmbiguous => "more than one folder or group has this name",
            Self::LocationFolderRequired => {
                "more than one folder could hold this path. Name the folder"
            }
            Self::LocationNotFound => "nothing is published there in this selection",
            Self::LeftOutForSize => {
                "AIRK left this folder out of the index because the index was over a size limit"
            }
            Self::RepositoryNotFound => "the directory exists and is not a detected repository",
            Self::RepositoryUnresolved => "the repository boundary evidence does not settle it",
            Self::SelectionEmpty => "nothing is left after the inclusions and exclusions",
            Self::SelectionTooLarge => "the selection names too many locations",
            Self::GroupReviewRequired => "review the group before using it",
            Self::RecipeFilterUnsupported => {
                "this saved search excludes a path prefix, which a search no longer applies"
            }
            Self::ContinuationInvalid => ContinuationRefusedText::INVALID,
            Self::ContinuationMismatch => ContinuationRefusedText::MISMATCH,
            Self::StaleContinuation => ContinuationRefusedText::STALE,
            Self::ReadContextChanged => {
                "the selection or a publication changed since this read began. Start again"
            }
            Self::BriefScopeTooLarge => {
                "the selection does not fit a briefing. Choose fewer locations, or ask for the detail"
            }
            Self::ScopedReadUnavailable => {
                "read is outside the installed authority or cannot be safely scoped"
            }
            Self::ReadAttemptExpired => {
                "the call's time ran out before the read. Send it again with a new attempt"
            }
            Self::ReferenceInvalid => "the reference is damaged, incomplete or of another version",
            Self::ReferenceChanged => {
                "the indexed file no longer has the cited content. Verify the reference to see its state"
            }
            Self::ReferenceNotFound => "the reference names nothing in this selection",
        })
    }
}
impl std::error::Error for EvidenceRefused {}

struct ContinuationRefusedText;
impl ContinuationRefusedText {
    const INVALID: &str = "the page token is damaged or out of range";
    const MISMATCH: &str = "the page token belongs to another request";
    const STALE: &str = "the results changed. Start again without the page token";
}

impl From<read_continuation::ContinuationRefused> for EvidenceRefused {
    fn from(refused: read_continuation::ContinuationRefused) -> Self {
        match refused {
            read_continuation::ContinuationRefused::Invalid => Self::ContinuationInvalid,
            read_continuation::ContinuationRefused::Mismatch => Self::ContinuationMismatch,
            read_continuation::ContinuationRefused::Stale => Self::StaleContinuation,
        }
    }
}

impl ResultFilters {
    /// The filters of a saved recipe, or of a native read that takes the same
    /// inputs. A test counted as code there, so `code` keeps both categories,
    /// and `unknown` is `misc`. A recipe that excludes a path prefix is refused:
    /// a location exclusion covers whole path components, which is not the same.
    pub fn from_recipe(
        language: Option<String>,
        kind: Option<EvidenceKind>,
        excludes_path_prefix: bool,
    ) -> anyhow::Result<Self> {
        if excludes_path_prefix {
            return Err(EvidenceRefused::RecipeFilterUnsupported.into());
        }
        if language
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.len() > 128)
        {
            return Err(crate::read_arguments::ReadArgumentError::new(
                "invalid_arguments",
                "language",
                "language must contain 1..128 bytes",
            )
            .into());
        }
        Ok(Self {
            categories: match kind {
                None => vec![],
                Some(EvidenceKind::Code) => vec![ResultCategory::Code, ResultCategory::Tests],
                Some(EvidenceKind::Document) => vec![ResultCategory::Documents],
                Some(EvidenceKind::Configuration) => vec![ResultCategory::Configuration],
                Some(EvidenceKind::Unknown) => vec![ResultCategory::Misc],
            },
            languages: language.into_iter().collect(),
            ..Self::default()
        })
    }
}

impl EvidenceReadRequest {
    /// The request digest of the sequence, after the service settled the limits.
    /// The page token, context, refresh and deadline are not part of it.
    pub fn digest(&self, limits: &ReadLimits) -> Result<Sha256Digest> {
        read_continuation::request_digest(&self.base, &self.locations, &self.operation, limits)
    }

    /// Checks that need no service state, in the contract's order: the
    /// operation's own form, then the refresh rules.
    pub fn check(&self) -> Result<ReadLimits, EvidenceRefused> {
        let limits = self.operation.settle(self.limits)?;
        match &self.operation {
            EvidenceOperation::Search(input) => input.check_terms()?,
            EvidenceOperation::Read(input) => {
                input.validate().map_err(|error| {
                    error
                        .downcast::<EvidenceRefused>()
                        .unwrap_or(EvidenceRefused::InvalidArguments)
                })?;
            }
            EvidenceOperation::Overview(input) => input
                .validate()
                .map_err(|_| EvidenceRefused::InvalidArguments)?,
            // Decoding checked the form of a map.
            EvidenceOperation::Map(_) => {}
            EvidenceOperation::Verify(input) => {
                EvidenceReference::parse(&input.reference)?;
                // One answer has no pages.
                if self.continuation.is_some() {
                    return Err(EvidenceRefused::InvalidArguments);
                }
            }
        }
        if let Some(context) = &self.context {
            context
                .validate()
                .map_err(|_| EvidenceRefused::InvalidArguments)?;
        }
        if !self.refresh.is_empty()
            && (self.continuation.is_some()
                || self.context.is_some()
                || !matches!(
                    self.operation,
                    EvidenceOperation::Search(_) | EvidenceOperation::Map(_)
                )
                || self.locations != LocationRequest::default()
                || !self
                    .refresh
                    .is_sorted_by(|one, next| one.index_id < next.index_id))
        {
            // A refresh is only for a whole base, on the first page of a
            // search or a map, and names each folder once.
            return Err(EvidenceRefused::InvalidArguments);
        }
        Ok(limits)
    }
}

/// One member's part of a read. The service sends it to that folder's worker,
/// whose session holds the member's authorized base. `selection` can only
/// narrow that base: the worker checks it lies inside, compiles it against
/// the same publication and admits nothing else.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceMember {
    /// Who reads, as the service resolved it. An owner's read runs on an
    /// agent-owned worker lease, so the lease does not tell. The public
    /// request has no such field, and nothing here widens what is read.
    pub audience: ReadAudience,
    pub index_id: IndexId,
    /// The enabled roots, the primary first, as the catalog registered them.
    pub roots: Vec<TreeRoot>,
    /// What this read selects in the member.
    pub selection: MemberSelection,
    /// Requested inclusions, each of which must hold a published path in the
    /// base.
    pub included: Vec<Location>,
    /// Requested exclusions, proved against the base the same way before
    /// they apply.
    pub excluded: Vec<Location>,
    /// Requested repository arms, which must be settled repositories.
    pub repositories: Vec<Location>,
    /// This folder's own entry of the request.
    pub refresh: Option<FinishedRefresh>,
    pub operation: MemberOperation,
}

/// A member's finished refresh. If the folder's stored check is of another
/// job, attempt or publication, freshness is derived without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishedRefresh {
    pub job_id: Sha256Digest,
    pub attempt: u32,
    pub publication: RevisionToken,
}

impl FinishedRefresh {
    pub const fn attempt(&self) -> RefreshAttempt {
        RefreshAttempt {
            job_id: self.job_id,
            attempt: self.attempt,
        }
    }
}

impl From<FolderRefresh> for FinishedRefresh {
    fn from(folder: FolderRefresh) -> Self {
        Self {
            job_id: folder.job_id,
            attempt: folder.attempt,
            publication: folder.publication,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MemberOperation {
    /// The first `depth` eligible results of this member in the requested
    /// order, and how many there are.
    Search { input: SearchInput, depth: u32 },
    /// One file by its published spelling in this member: its lines, or
    /// T10's document request when the file is a document.
    Read {
        request: DocumentRequest,
        lines: Option<LineSpan>,
        /// [`document_binding`] of the caller's request and scope. An excerpt
        /// token is good only for the binding it was issued under.
        binding: Sha256Digest,
        /// What the reply may still use for this member's gaps and output,
        /// serialized, after the service's envelope, status and any old tool
        /// shape. The output is paged or cut at it, never refused for size
        /// while one line or one excerpt byte fits.
        payload_bytes: u64,
        /// What a reference names. The read is refused once the indexed file
        /// has other content, and the passage is the cited one.
        cited: Option<Box<CitedPassage>>,
    },
    /// One page of the outline of one file by its published spelling.
    Outline {
        path: String,
        start: u32,
        count: u32,
        payload_bytes: u64,
    },
    /// Whether `selection` holds a published file at each of these places, in
    /// the same order. The resolver asks this when more than one folder or
    /// root could hold a typed path, and for a member that a read proves
    /// typed locations in without returning anything from it. The member's
    /// `included`, `excluded` and `repositories` are proved as for any read,
    /// also when `at` is empty.
    Locate {
        at: Vec<Location>,
        /// Only a file at exactly the place counts, not a directory above one.
        files: bool,
    },
    /// The member's claims, no further than the page needs.
    Overview(Box<MemberOverview>),
    /// One batch of the lookups that a map asks for.
    Map(Box<MemberMapAsk>),
    /// The state of one cited file at its place.
    CitedFile {
        at: Location,
        content_hash: Sha256Digest,
    },
    /// The files of the selection that have this content.
    Copies { content_hash: Sha256Digest },
}

/// The passage that a reference names, with the content it was cited in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedPassage {
    pub content_hash: Sha256Digest,
    pub location: crate::DocumentLocation,
}

/// What a document excerpt token is bound to beside the publication and the
/// document's own selectors: the caller's complete request and the effective
/// scope. Both are stable across a reconnect and hold no grant nonce, so an
/// unchanged request continues, and a changed folder spelling, limit or detail
/// does not. An old tool shape binds the request it translates to.
pub fn document_binding(request: &Sha256Digest, scope: &Sha256Digest) -> Sha256Digest {
    framed_digest(
        b"airk/evidence-read/document-binding/1",
        &[request.as_bytes(), scope.as_bytes()],
    )
}

/// What one member's gaps and output may use, serialized. It holds 512
/// ordinary search rows at 2 KiB each, and the largest reply a read may ask
/// for. A search prefix that does not fit is cut with `size_budget` and is not
/// stable, so no page token continues it.
pub const MAX_MEMBER_PAYLOAD_BYTES: u64 = 1024 * 1024;
/// The private frame of one member's reply between the worker and the
/// service: the payload, and room for the member's freshness and the query
/// envelope. Other native replies keep the ordinary frame.
pub const MEMBER_REPLY_FRAME_BYTES: usize = MAX_MEMBER_PAYLOAD_BYTES as usize + 64 * 1024;

/// One result of a member and its relevance rank there, from 0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberHit {
    pub rank: u32,
    pub result: SearchResult,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSearch {
    pub hits: Vec<MemberHit>,
    /// Eligible results of this member. `Exact` only when every one was seen
    /// and none was cut.
    pub total: ResultTotal,
    /// The member's prefix is complete up to `hits.len()`, so a page token
    /// may continue from it.
    pub stable: bool,
    pub filtered: Option<FilterNotice>,
    /// The live check of each file of `hits`, in location order.
    pub verification: Vec<CitedSource>,
}

/// Files that share one content, at most this many named.
pub const MAX_NAMED_COPIES: usize = 2;

/// What one member knows of a cited file at its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CitedFileState {
    /// The live file has the cited content.
    Matched,
    Changed,
    /// The index holds the file, and nothing lies at its place now.
    Gone,
    /// The index does not hold the place, and nothing lies there.
    Absent,
    /// The index does not hold the place, so nothing there was read. What lies
    /// there, if anything, is not told.
    NotIndexed,
    /// Nothing proves its state.
    Unchecked,
}

/// The files of one member that have the asked content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberCopies {
    /// The first [`MAX_NAMED_COPIES`] files, in location order, that hold the
    /// content now.
    pub places: Vec<PublishedPlace>,
    pub count: u32,
    /// Every file of the selection was compared, and every one that the index
    /// names was checked live.
    pub complete: bool,
    /// The live check found a file that the index lists with the content
    /// changed or gone, so the index of this folder is not current.
    #[serde(default)]
    pub contradicted: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MemberOutput {
    Search(MemberSearch),
    Read(Box<ReadOutput>),
    /// One answer per place of [`MemberOperation::Locate`].
    Located(Vec<bool>),
    Overview(Box<MemberProfile>),
    Map(Box<MemberMap>),
    CitedFile(CitedFileState),
    Copies(MemberCopies),
}

/// What one worker read, from exactly one publication.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceMemberPage {
    pub revision: RevisionToken,
    pub freshness: FolderFreshness,
    pub gaps: Vec<CoverageGap>,
    pub output: MemberOutput,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum EvidenceMemberReply {
    Page(Box<EvidenceMemberPage>),
    /// Nothing of this folder is published yet.
    Unpublished,
    /// `evaluated` is the publication the refusal was decided against. The
    /// service holds and checks it before it delivers the refusal, exactly as
    /// for a page.
    ///
    /// `total_lines` is the line count of the indexed file. The worker gives it
    /// only when it refused a read because the first line asked for lies after
    /// the last one, which it decides after the reader's access to the file.
    Refused {
        code: EvidenceRefused,
        evaluated: RevisionToken,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_lines: Option<u64>,
    },
    /// T10's typed document refusal, unchanged, with the same proof.
    ///
    /// For `unsupported_format`, `known` means only that the last complete
    /// scan lists this exact file as left out, inside what the reader may
    /// read. It is false for a name that T10 judged alone, for an indexed
    /// document that holds no text, and for every agent that does not read the
    /// whole folder with nothing withheld in any root: the list is a sample
    /// that withheld files share. An agent is told `unsupported_format` only
    /// for a known file. Otherwise it gets the ordinary location refusal,
    /// because the name alone is refused as absent where something is
    /// withheld. Every other code is known.
    DocumentRefused {
        code: crate::agent_assist::tools::AgentToolErrorCode,
        evaluated: RevisionToken,
        known: bool,
    },
}

mod schema;
pub use schema::schema_document;

#[cfg(test)]
mod tests;

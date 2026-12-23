// SPDX-License-Identifier: Apache-2.0
//! The five everyday reads as typed requests (read contract section 7).
//!
//! Every option of `search`, `read`, `overview`, `map` and `verify` is declared
//! here once. The same types parse command-line flags (Clap) and the `args` of
//! a batch line (serde), and [`ReadRequest::validate`] checks both. Scope,
//! locations, refresh, timeouts and output are command-line only: a batch line
//! can never set them. Core types carry the shared vocabulary; values decode
//! through their serde forms, so the CLI never keeps a second spelling table.
use super::reply::{CliFailure, Format};
use airk_core::{
    agent_assist::{document::CellRange, tools::MAX_QUERY_BYTES},
    change_map::MAX_CHANGE_BYTES,
    evidence_read::{EvidenceRefused, LineSpan, MAX_READ_LINES, MAX_REPLY_BYTES, MIN_REPLY_BYTES},
    evidence_reference::EvidenceReference,
    index_catalog::{label, relative_path},
    location_selection::{LocationRequest, LocationSelector},
    project_profile::{MAX_CLAIM_TEXT, ProfileFocus, RelationshipFocus},
    result_page::{
        HitKind, MAP_PAGE, MAX_PAGE, MatchMode, ResultCategory, ResultFilters, ResultOrder,
        SEARCH_PAGE,
    },
    search_expression::{
        self, KIND_VALUES as HIT_KINDS, MATCH_VALUES as MATCH_MODES, SearchExpressionFields,
        TYPE_VALUES as CATEGORIES,
    },
};
use clap::builder::{PossibleValuesParser, TypedValueParser};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::time::Duration;

/// Bytes in a target. A query and a component keep their native limits,
/// [`MAX_QUERY_BYTES`] and [`MAX_CLAIM_TEXT`].
pub const MAX_READ_TEXT_BYTES: usize = 4_096;
/// Bytes in an opaque continuation or document path.
pub const MAX_TOKEN_BYTES: usize = 4_096;
/// Bytes in a section, column header, phrase or worksheet name.
pub const MAX_SELECTOR_TEXT_BYTES: usize = 512;
pub const MAX_SHEET_BYTES: usize = 256;

// The spellings each Core enum accepts on the command line. A value decodes
// through the Core type's serde form with `-` read as `_`, so a wrong entry
// here fails to decode instead of inventing a value.
const ORDERS: &[&str] = &["best", "code-first", "documents-first", "category", "path"];
const PROFILE_FOCUSES: &[&str] = &[
    "locations",
    "stack",
    "components",
    "interfaces",
    "dependencies",
    "deployment",
    "tests",
    "guidance",
    "requirements",
];
const RELATIONSHIP_FOCUSES: &[&str] = &[
    "callers",
    "callees",
    "tests",
    "contracts",
    "consumers",
    "trace",
];

fn core_value<T>(names: &'static [&'static str]) -> impl TypedValueParser<Value = T>
where
    T: DeserializeOwned + Clone + Send + Sync + 'static,
{
    PossibleValuesParser::new(names)
        .try_map(|name: String| serde_json::from_value::<T>(Value::String(name.replace('-', "_"))))
}

/// Per-request controls. A batch line may set these.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadControls {
    /// Fail with strict_unmet unless coverage, freshness and verification meet this read's needs.
    #[arg(long)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub strict: bool,
    /// Add supporting reasons, rule IDs and provenance.
    #[arg(long)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub detail: bool,
    /// The reply byte limit of this read, 16384 to 1048576 (default 262144).
    // The type refuses zero for the flag and for a batch line alike.
    #[arg(long, value_name = "BYTES")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<std::num::NonZeroU64>,
}

/// Result filters, order and page for `search` and `map`. A batch line may set these.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args, Serialize, Deserialize)]
#[serde(default)]
pub struct ResultOptions {
    /// Keep results of this category (repeatable).
    #[arg(long = "type", value_name = "TYPE", value_parser = core_value::<ResultCategory>(CATEGORIES))]
    #[serde(rename = "type", skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<ResultCategory>,
    /// Remove results of this category (repeatable). Exclusions win.
    #[arg(long = "exclude-type", value_name = "TYPE", value_parser = core_value::<ResultCategory>(CATEGORIES))]
    #[serde(rename = "exclude_type", skip_serializing_if = "Vec::is_empty")]
    pub exclude_types: Vec<ResultCategory>,
    /// Keep results with this exact indexed language label (repeatable).
    #[arg(long = "language", value_name = "LANGUAGE")]
    #[serde(rename = "language", skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    /// Keep files ending with this lower-case suffix, such as .xlsx (repeatable).
    #[arg(long = "ext", value_name = "SUFFIX")]
    #[serde(rename = "ext", skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    /// Remove files ending with this lower-case suffix (repeatable).
    #[arg(long = "exclude-ext", value_name = "SUFFIX")]
    #[serde(rename = "exclude_ext", skip_serializing_if = "Vec::is_empty")]
    pub exclude_extensions: Vec<String>,
    /// Keep code, including test code.
    #[arg(long)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub code_only: bool,
    /// Remove documents; configuration stays visible.
    #[arg(long)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_documents: bool,
    /// Result order.
    #[arg(long, value_name = "ORDER", value_parser = core_value::<ResultOrder>(ORDERS))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<ResultOrder>,
    /// Results per page, 1 to 32 (default 8 for search, 4 for map).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=MAX_PAGE as i64))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Continue from the previous page's continuation with the same request.
    #[arg(long = "continue", value_name = "TOKEN")]
    #[serde(rename = "continue", skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
}

/// `search <query>` or `search --expr <expression>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchArgs {
    /// The text to find. Shell quotes only group words.
    #[arg(
        value_name = "QUERY",
        required = false,
        required_unless_present = "expr",
        default_value = "",
        hide_default_value = true
    )]
    pub query: String,
    /// Search expression preview. Give the expression as one shell argument.
    #[arg(
        long,
        value_name = "EXPRESSION",
        conflicts_with_all = [
            "query", "match_mode", "kind", "types", "exclude_types", "languages",
            "extensions", "exclude_extensions", "code_only", "hide_documents"
        ]
    )]
    #[serde(skip)]
    pub expr: Option<String>,
    /// terms (default) finds passages with every word, so use a few words, not a question;
    /// phrase finds contiguous text; exact finds one identifier or requirement ID.
    #[arg(long = "match", value_name = "MODE", value_parser = core_value::<MatchMode>(MATCH_MODES))]
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    pub match_mode: Option<MatchMode>,
    /// Keep hits of this kind.
    #[arg(long, value_name = "KIND", value_parser = core_value::<HitKind>(HIT_KINDS))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<HitKind>,
    #[command(flatten)]
    #[serde(flatten)]
    pub results: ResultOptions,
    #[command(flatten)]
    #[serde(flatten)]
    pub controls: ReadControls,
}

/// `map <target>` or `map --change <description>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args, Serialize, Deserialize)]
#[serde(default)]
pub struct MapArgs {
    /// A symbol, indexed path, path:line, phrase or requirement ID.
    #[arg(value_name = "TARGET")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// A written change to map instead of a target.
    #[arg(long, value_name = "DESCRIPTION", conflicts_with = "target")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// Follow one relationship.
    #[arg(long, value_name = "FOCUS", value_parser = core_value::<RelationshipFocus>(RELATIONSHIP_FOCUSES))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<RelationshipFocus>,
    #[command(flatten)]
    #[serde(flatten)]
    pub results: ResultOptions,
    #[command(flatten)]
    #[serde(flatten)]
    pub controls: ReadControls,
}

/// `read <path>` with selectors, or `read --ref <citation>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadArgs {
    /// Indexed document path, relative to its folder; qualify it as FOLDER:PATH.
    #[arg(value_name = "PATH")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Reopen the span of a citation reference.
    #[arg(long = "ref", value_name = "CITATION", conflicts_with = "path")]
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Inclusive one-based line range, such as 81:97.
    #[arg(long, value_name = "START:END")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<String>,
    /// The definitions of a code file or the headings of a document instead of its text.
    #[arg(long)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub outline: bool,
    /// Exact heading, or heading path joined with " / ".
    #[arg(long, value_name = "HEADING")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// One-based slide number.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide: Option<u32>,
    /// One-based original paragraph number.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<u32>,
    /// One-based original table number.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<u32>,
    /// One-based original row number, with --table or --sheet.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    /// Exact worksheet name.
    #[arg(long, value_name = "NAME")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// A1 cell or inclusive A1 rectangle, with --sheet.
    #[arg(long, value_name = "CELLS")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// Worksheet column header, with --sheet; add --row or --phrase to choose the row.
    #[arg(long, value_name = "HEADER")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// Literal phrase within the document.
    #[arg(long, value_name = "TEXT")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phrase: Option<String>,
    /// Continue a long passage from the previous reply's continuation.
    #[arg(long = "continue", value_name = "TOKEN")]
    #[serde(rename = "continue", skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    #[command(flatten)]
    #[serde(flatten)]
    pub controls: ReadControls,
}

/// `overview [component]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args, Serialize, Deserialize)]
#[serde(default)]
pub struct OverviewArgs {
    /// Start from one component.
    #[arg(value_name = "COMPONENT")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// The compact briefing.
    #[arg(long)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub brief: bool,
    /// Start from a known indexed path instead of a component.
    #[arg(long, value_name = "PATH", conflicts_with = "component")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// Narrow to one part of the profile.
    #[arg(long, value_name = "FOCUS", value_parser = core_value::<ProfileFocus>(PROFILE_FOCUSES))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<ProfileFocus>,
    /// Continue from the previous reply's continuation with the same request.
    #[arg(long = "continue", value_name = "TOKEN")]
    #[serde(rename = "continue", skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    #[command(flatten)]
    #[serde(flatten)]
    pub controls: ReadControls,
}

/// `verify <citation>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args, Serialize, Deserialize)]
#[serde(default)]
pub struct VerifyArgs {
    /// The reference (ref_…) of a cited place in an earlier reply, given with --json and --markdown.
    #[arg(value_name = "CITATION")]
    pub citation: String,
    #[command(flatten)]
    #[serde(flatten)]
    pub controls: ReadControls,
}

/// One of the five reads, as a flag set or a batch line names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadRequest {
    Search(SearchArgs),
    Read(ReadArgs),
    Overview(OverviewArgs),
    Map(MapArgs),
    Verify(VerifyArgs),
}

/// The five read command names, in Help order.
pub const READ_COMMANDS: [&str; 5] = ["overview", "search", "map", "read", "verify"];

const CONTROL_FIELDS: &[&str] = &["strict", "detail", "max_bytes"];
const RESULT_FIELDS: &[&str] = &[
    "type",
    "exclude_type",
    "language",
    "ext",
    "exclude_ext",
    "code_only",
    "hide_documents",
    "sort",
    "limit",
    "continue",
];
const SEARCH_FIELDS: &[&str] = &["query", "match", "kind"];
const MAP_FIELDS: &[&str] = &["target", "change", "focus"];
const READ_FIELDS: &[&str] = &[
    "path", "ref", "lines", "outline", "section", "slide", "block", "table", "row", "sheet",
    "range", "column", "phrase", "continue",
];
const OVERVIEW_FIELDS: &[&str] = &["component", "brief", "at", "focus", "continue"];
const VERIFY_FIELDS: &[&str] = &["citation"];
/// Names a batch line may never use: the batch's scope is given once, and a
/// line cannot refresh, nest a batch or choose output.
const COMMAND_LINE_ONLY: &[&str] = &[
    "in",
    "path",
    "repo",
    "exclude_path",
    "scope",
    "locations",
    "include",
    "exclude",
    "refresh",
    "batch",
    "input",
    "timeout",
    "select",
    "json",
    "markdown",
];

impl ReadRequest {
    pub fn command(&self) -> &'static str {
        match self {
            Self::Search(_) => "search",
            Self::Read(_) => "read",
            Self::Overview(_) => "overview",
            Self::Map(_) => "map",
            Self::Verify(_) => "verify",
        }
    }

    pub fn controls(&self) -> &ReadControls {
        match self {
            Self::Search(args) => &args.controls,
            Self::Read(args) => &args.controls,
            Self::Overview(args) => &args.controls,
            Self::Map(args) => &args.controls,
            Self::Verify(args) => &args.controls,
        }
    }

    /// The fields a batch line may give for `command`, or `None` for a
    /// command that is not one of the five reads.
    pub fn line_fields(command: &str) -> Option<Vec<&'static str>> {
        let (own, results) = match command {
            "search" => (SEARCH_FIELDS, true),
            "map" => (MAP_FIELDS, true),
            "read" => (READ_FIELDS, false),
            "overview" => (OVERVIEW_FIELDS, false),
            "verify" => (VERIFY_FIELDS, false),
            _ => return None,
        };
        let mut fields = own.to_vec();
        if results {
            fields.extend(RESULT_FIELDS);
        }
        fields.extend(CONTROL_FIELDS);
        Some(fields)
    }

    /// Decode the `args` of one batch line. Every key must be a field of
    /// `command`; a scope, location, refresh or output key is refused by name.
    pub fn from_line(command: &str, args: Map<String, Value>) -> Result<Self, String> {
        let Some(fields) = Self::line_fields(command) else {
            return Err(if command == "batch" {
                "a batch cannot contain a batch".into()
            } else {
                "\"command\" must be one of overview, search, map, read or verify".into()
            });
        };
        for key in args.keys() {
            if fields.contains(&key.as_str()) {
                continue;
            }
            return Err(if COMMAND_LINE_ONLY.contains(&key.as_str()) {
                format!(
                    "\"{key}\" cannot be set in a batch line; give scope and locations once on the batch command line"
                )
            } else {
                format!("an unknown argument; {command} takes {}", fields.join(", "))
            });
        }
        let args = Value::Object(args);
        let decoded = match command {
            "search" => serde_json::from_value(args).map(Self::Search),
            "map" => serde_json::from_value(args).map(Self::Map),
            "read" => serde_json::from_value(args).map(Self::Read),
            "overview" => serde_json::from_value(args).map(Self::Overview),
            _ => serde_json::from_value(args).map(Self::Verify),
        };
        decoded.map_err(|error| format!("invalid {command} arguments: {}", decode_reason(&error)))
    }

    /// Check what the types cannot express. The same rules apply to flags
    /// and to batch lines; every failure exits 2.
    pub fn validate(&self) -> Result<(), CliFailure> {
        if let Some(bytes) = self.controls().max_bytes
            && !(MIN_REPLY_BYTES..=MAX_REPLY_BYTES).contains(&bytes.get())
        {
            return Err(invalid_argument(
                &format!("--max-bytes must be {MIN_REPLY_BYTES} to {MAX_REPLY_BYTES}."),
                "airk search <query> --max-bytes 65536",
            ));
        }
        match self {
            Self::Search(args) => {
                if args.expression_fields()?.is_some() {
                    return args.results.check_token();
                }
                text("query", &args.query, MAX_QUERY_BYTES)?;
                if args.query.chars().any(char::is_control) {
                    return Err(invalid_argument(
                        "The query must be one line of text without control characters.",
                        "airk search \"settlement date\" --match phrase",
                    ));
                }
                args.results.filters()?;
                args.results.check_token()
            }
            Self::Map(args) => {
                match (&args.target, &args.change) {
                    (Some(target), None) => text("target", target, MAX_READ_TEXT_BYTES)?,
                    (None, Some(change)) => text("--change", change, MAX_CHANGE_BYTES)?,
                    (None, None) => return Err(map_target_required()),
                    (Some(_), Some(_)) => {
                        return Err(invalid_argument(
                            "Give a target or --change, not both.",
                            "airk map <target>",
                        ));
                    }
                }
                args.results.filters()?;
                args.results.check_token()
            }
            Self::Read(args) => args.validate(),
            Self::Overview(args) => {
                if args.component.is_some() && args.at.is_some() {
                    return Err(invalid_argument(
                        "Give a component or --at, not both.",
                        "airk overview --at <path>",
                    ));
                }
                if let Some(component) = &args.component {
                    text("component", component, MAX_CLAIM_TEXT)?;
                }
                if let Some(at) = &args.at
                    && (at.len() > MAX_TOKEN_BYTES || location_selector(at).is_err())
                {
                    return Err(CliFailure::usage(
                        "invalid_location",
                        "--at is not an indexed location relative to its folder. Use / between parts, . for the folder itself, and FOLDER:PATH to name a folder.",
                    )
                    .with_hint("airk overview --in Work --at ."));
                }
                optional_token("--continue", args.continuation.as_deref())
            }
            Self::Verify(args) => reference(&args.citation),
        }
    }
}

impl SearchArgs {
    pub(crate) fn expression_fields(&self) -> Result<Option<SearchExpressionFields>, CliFailure> {
        self.expr
            .as_deref()
            .map(search_expression::parse)
            .transpose()
            .map_err(|error| {
                CliFailure::usage("invalid_argument", &format!("--expr: {error}"))
                    .with_hint("airk search --help")
            })
    }
}

impl ResultOptions {
    /// The Core filters these options select. Duplicates, bounds and suffix
    /// spelling are checked by decoding through S0's own rules.
    pub fn filters(&self) -> Result<ResultFilters, CliFailure> {
        let decoded: ResultFilters = serde_json::from_value(json!({
            "categories": self.types,
            "exclude_categories": self.exclude_types,
            "languages": self.languages,
            "extensions": self.extensions,
            "exclude_extensions": self.exclude_extensions,
        }))
        .map_err(|error| {
            invalid_argument(
                &format!(
                    "Invalid result filter: {}. Suffixes are lower case and start with a dot.",
                    decode_reason(&error)
                ),
                "airk search <query> --ext .xlsx --exclude-type tests",
            )
        })?;
        let mut filters = decoded;
        if self.code_only {
            for category in [ResultCategory::Code, ResultCategory::Tests] {
                if !filters.categories.contains(&category) {
                    filters.categories.push(category);
                }
            }
        }
        if self.hide_documents
            && !filters
                .exclude_categories
                .contains(&ResultCategory::Documents)
        {
            filters.exclude_categories.push(ResultCategory::Documents);
        }
        Ok(filters)
    }

    /// The page size: the request's, or the command's default.
    pub fn page_size(&self, command: &str) -> usize {
        self.limit.map_or(
            if command == "map" {
                MAP_PAGE
            } else {
                SEARCH_PAGE
            },
            |limit| limit as usize,
        )
    }

    fn check_token(&self) -> Result<(), CliFailure> {
        if self
            .limit
            .is_some_and(|limit| limit == 0 || limit as usize > MAX_PAGE)
        {
            return Err(invalid_argument(
                &format!("--limit must be 1 to {MAX_PAGE}."),
                "airk search <query> --limit 12",
            ));
        }
        optional_token("--continue", self.continuation.as_deref())
    }
}

impl ReadArgs {
    fn validate(&self) -> Result<(), CliFailure> {
        let selectors = [
            ("--lines", self.lines.is_some()),
            ("--outline", self.outline),
            ("--section", self.section.is_some()),
            ("--slide", self.slide.is_some()),
            ("--block", self.block.is_some()),
            ("--table", self.table.is_some()),
            ("--row", self.row.is_some()),
            ("--sheet", self.sheet.is_some()),
            ("--range", self.range.is_some()),
            ("--column", self.column.is_some()),
            ("--phrase", self.phrase.is_some()),
        ];
        let given: Vec<&str> = selectors
            .iter()
            .filter(|(_, present)| *present)
            .map(|(name, _)| *name)
            .collect();
        match (&self.path, &self.reference) {
            (None, None) => {
                return Err(invalid_argument(
                    "Name a document path or a citation with --ref.",
                    "airk read <path> --lines 81:97",
                ));
            }
            (Some(_), Some(_)) => {
                return Err(invalid_argument(
                    "Give a path or --ref, not both.",
                    "airk read --ref <citation>",
                ));
            }
            (None, Some(reference)) => {
                self::reference(reference)?;
                if let Some(first) = given.first() {
                    return Err(incompatible(&format!(
                        "--ref reopens the cited span; {first} cannot be added."
                    )));
                }
            }
            (Some(path), None) => document_path("path", path)?,
        }
        for (name, exclusive) in [
            ("--lines", self.lines.is_some()),
            ("--outline", self.outline),
        ] {
            if exclusive && given.len() > 1 {
                let other = given
                    .iter()
                    .find(|selector| **selector != name)
                    .unwrap_or(&name);
                return Err(incompatible(&format!(
                    "{name} cannot be combined with {other}."
                )));
            }
        }
        if self.outline && self.controls.detail {
            return Err(incompatible("--outline cannot be combined with --detail."));
        }
        if let Some(lines) = &self.lines
            && !line_range(lines)?.validate()
        {
            return Err(invalid_argument(
                &format!("--lines names more than {MAX_READ_LINES} lines. Read them in parts."),
                "airk read <path> --lines 1:2000",
            ));
        }
        let parts: Vec<&str> = [
            ("--section", self.section.is_some()),
            ("--slide", self.slide.is_some()),
            ("--block", self.block.is_some()),
            ("--table", self.table.is_some()),
            ("--sheet", self.sheet.is_some()),
        ]
        .into_iter()
        .filter(|(_, present)| *present)
        .map(|(name, _)| name)
        .collect();
        if let [first, second, ..] = parts.as_slice() {
            return Err(incompatible(&format!(
                "{first} cannot be combined with {second}."
            )));
        }
        if self.row.is_some() && self.table.is_none() && self.sheet.is_none() {
            return Err(incompatible("--row needs --table or --sheet."));
        }
        if self.row.is_some() && self.range.is_some() {
            return Err(incompatible("--row cannot be combined with --range."));
        }
        if self.range.is_some() && self.sheet.is_none() {
            return Err(incompatible("--range needs --sheet."));
        }
        if self.column.is_some() && self.sheet.is_none() {
            return Err(incompatible("--column needs --sheet."));
        }
        if [self.slide, self.block, self.table, self.row].contains(&Some(0)) {
            return Err(invalid_argument(
                "Slide, block, table and row numbers start at 1.",
                "airk read <path> --slide 4",
            ));
        }
        if let Some(range) = &self.range
            && CellRange::parse(range).is_none()
        {
            return Err(invalid_argument(
                "--range is not an A1 cell or rectangle.",
                "airk read <path> --sheet <name> --range D18",
            ));
        }
        for (name, value, limit) in [
            ("--section", &self.section, MAX_SELECTOR_TEXT_BYTES),
            ("--sheet", &self.sheet, MAX_SHEET_BYTES),
            ("--column", &self.column, MAX_SELECTOR_TEXT_BYTES),
            ("--phrase", &self.phrase, MAX_SELECTOR_TEXT_BYTES),
        ] {
            if let Some(value) = value {
                text(name, value, limit)?;
            }
        }
        optional_token("--continue", self.continuation.as_deref())
    }
}

/// The inclusive line range of `--lines START:END`.
pub fn line_range(value: &str) -> Result<LineSpan, CliFailure> {
    LineSpan::written(value).ok_or_else(|| {
        invalid_argument(
            "--lines is not START:END with 1 <= START <= END.",
            "airk read <path> --lines 81:97",
        )
    })
}

/// Where a read looks: one base, given once, and its narrowing locations.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args)]
pub struct ScopeOptions {
    /// The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID.
    #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
    pub base: Option<String>,
    /// Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable).
    #[arg(long = "path", value_name = "DIRECTORY")]
    pub paths: Vec<String>,
    /// Include one detected repository up to its nested repositories; . is the folder itself (repeatable).
    #[arg(long = "repo", value_name = "DIRECTORY")]
    pub repos: Vec<String>,
    /// Subtract a subtree from every inclusion (repeatable).
    #[arg(long = "exclude-path", value_name = "DIRECTORY")]
    pub exclude_paths: Vec<String>,
}

/// The base a read names. Resolution to authorized folders is native.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum ReadBase {
    Folder(String),
    Group(String),
    /// A bare name or stable ID; the service resolves it or refuses an
    /// ambiguous one.
    Name(String),
}

/// A typed scope: the base, or none for the working directory's default,
/// and the S0 location request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeRequest {
    pub base: Option<ReadBase>,
    pub locations: LocationRequest,
}

impl ScopeRequest {
    /// Whether the request narrows its base with any location.
    pub fn narrows(&self) -> bool {
        self.locations.include.is_some() || !self.locations.exclude.is_empty()
    }
}

impl ScopeOptions {
    /// Parse the base and every selector. A malformed one exits 2; nothing
    /// is dropped and nothing reaches the service.
    pub fn parse(&self) -> Result<ScopeRequest, CliFailure> {
        let base = self.base.as_deref().map(read_base).transpose()?;
        let mut include = Vec::new();
        for (mode, values, option) in [
            ("subtree", &self.paths, "--path"),
            ("repository", &self.repos, "--repo"),
        ] {
            for value in values {
                include.push(json!({"mode": mode, "at": selector(option, value)?}));
            }
        }
        let exclude = self
            .exclude_paths
            .iter()
            .map(|value| selector("--exclude-path", value))
            .collect::<Result<Vec<_>, _>>()?;
        let mut request = Map::new();
        if !include.is_empty() {
            request.insert("include".into(), Value::Array(include));
        }
        if !exclude.is_empty() {
            request.insert("exclude".into(), Value::Array(exclude));
        }
        let locations = serde_json::from_value(Value::Object(request)).map_err(|error| {
            CliFailure::usage(
                "invalid_location",
                &format!(
                    "The locations cannot be used together: {}.",
                    decode_reason(&error)
                ),
            )
            .with_hint("airk search <query> --in <folder> --path <directory>")
        })?;
        Ok(ScopeRequest { base, locations })
    }
}

pub fn read_base(value: &str) -> Result<ReadBase, CliFailure> {
    let (kind, name) = if let Some(name) = value.strip_prefix("folder:") {
        (Some(true), name)
    } else if let Some(name) = value.strip_prefix("group:") {
        (Some(false), name)
    } else {
        (None, value)
    };
    if label(name).is_err() {
        return Err(CliFailure::usage(
            "invalid_location",
            "--in is not the name or ID of a folder or group.",
        )
        .with_hint("airk search <query> --in group:<name>"));
    }
    Ok(match kind {
        Some(true) => ReadBase::Folder(name.into()),
        Some(false) => ReadBase::Group(name.into()),
        None => ReadBase::Name(name.into()),
    })
}

/// `[FOLDER:]PATH` as an S0 selector.
pub fn location_selector(value: &str) -> Result<LocationSelector, String> {
    LocationSelector::written(value).map_err(|error| error.to_string())
}

fn selector(option: &str, value: &str) -> Result<Value, CliFailure> {
    let selector = location_selector(value).map_err(|_| {
        CliFailure::usage(
            "invalid_location",
            &format!(
                "{option} is not a literal directory relative to its folder. Use / between parts, . for the folder itself and FOLDER:PATH to name a folder; absolute paths, .., wildcards and backslashes are refused."
            ),
        )
        .with_hint("airk search <query> --in Work --path specs/Payments")
    })?;
    serde_json::to_value(selector)
        .map_err(|_| CliFailure::usage("invalid_location", &format!("{option} is not usable.")))
}

/// Why a value could not be decoded, without the value. A refused path or
/// query stays out of every error, because errors are logged and shared.
/// serde's own messages quote it; the messages of the Core types do not.
pub(crate) fn decode_reason(error: &serde_json::Error) -> String {
    let text = error.to_string();
    let Some((_, plain)) = [
        ("unknown variant ", "an unknown value"),
        ("unknown field ", "an unknown member"),
        ("invalid type: ", "a value of the wrong type"),
        ("invalid value: ", "a value that is not allowed"),
        ("invalid length ", "a value of the wrong length"),
    ]
    .into_iter()
    .find(|(start, _)| text.starts_with(start)) else {
        return text;
    };
    text.rsplit_once(", expected ").map_or_else(
        || plain.into(),
        |(_, wanted)| format!("{plain}, expected {wanted}"),
    )
}

fn document_path(option: &str, value: &str) -> Result<(), CliFailure> {
    let checked = location_selector(value)
        .ok()
        .filter(|selector| selector.path != "." && relative_path(&selector.path, false).is_ok());
    if checked.is_none() || value.len() > MAX_TOKEN_BYTES {
        return Err(CliFailure::usage(
            "invalid_location",
            &format!(
                "{option} is not an indexed file path relative to its folder. Use / between parts and FOLDER:PATH to name a folder."
            ),
        )
        .with_hint("airk read src/csv.rs --lines 81:97"));
    }
    Ok(())
}

fn text(name: &str, value: &str, limit: usize) -> Result<(), CliFailure> {
    if value.trim().is_empty() || value.len() > limit || value.contains('\0') {
        return Err(invalid_argument(
            &format!("{name} must be non-blank text of at most {limit} bytes."),
            "airk search \"settlement date\" --match phrase",
        ));
    }
    Ok(())
}

/// A citation reference, by the same parser as the service. Every damage has
/// the service's code, and is found before any request of a batch runs.
fn reference(value: &str) -> Result<(), CliFailure> {
    EvidenceReference::parse(value).map(drop).map_err(|_| {
        let refused = EvidenceRefused::ReferenceInvalid;
        CliFailure::usage(refused.code(), &sentence(&refused.to_string()))
            .with_hint(REFERENCE_INVALID)
    })
}

/// What to do about a damaged reference.
pub const REFERENCE_INVALID: &str =
    "Copy the complete ref of a citation from a --json or --markdown reply.";

/// A native reason as a sentence of its own.
pub fn sentence(message: &str) -> String {
    let mut characters = message.chars();
    let mut text: String = characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default();
    if !text.ends_with(['.', '!', '?']) {
        text.push('.');
    }
    text
}

fn token(name: &str, value: &str) -> Result<(), CliFailure> {
    if value.is_empty()
        || value.len() > MAX_TOKEN_BYTES
        || value.chars().any(char::is_control)
        || value.contains(' ')
    {
        return Err(invalid_argument(
            &format!("{name} is not a token returned by AIRK."),
            "airk verify <citation>",
        ));
    }
    Ok(())
}

fn optional_token(name: &str, value: Option<&str>) -> Result<(), CliFailure> {
    value.map_or(Ok(()), |value| token(name, value))
}

fn invalid_argument(message: &str, hint: &str) -> CliFailure {
    CliFailure::usage("invalid_argument", message).with_hint(hint)
}

fn incompatible(message: &str) -> CliFailure {
    CliFailure::usage("incompatible_selectors", message)
        .with_hint("airk read Payments.xlsx --sheet Payouts --range D18")
}

/// Bare `map`: the repository map moved to `overview`.
pub fn map_target_required() -> CliFailure {
    CliFailure::usage(
        "command_removed",
        "The repository map moved to \"airk overview\". To investigate a change, supply a target, for example \"airk map settlement_date\".",
    )
    .with_hint("airk overview")
}

/// The scope and time options as the caller wrote them, for a follow-up
/// command that repeats them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypedOptions {
    pub scope: ScopeOptions,
    pub timeout: Option<String>,
}

/// A checked single read, ready for its native method.
#[derive(Debug, PartialEq, Eq)]
pub struct CheckedRead {
    pub request: ReadRequest,
    pub typed: TypedOptions,
    pub scope: ScopeRequest,
    pub refresh: bool,
    pub select: Option<Vec<usize>>,
    pub timeout: Option<Duration>,
    pub format: Format,
}

/// The static `--refresh` refusals. Whether a group is partial, or the
/// caller may refresh every folder, is checked natively before any job.
pub fn refresh_allowed(scope: &ScopeRequest, continuation: bool) -> Result<(), CliFailure> {
    if continuation {
        return Err(CliFailure::usage(
            "refresh_refused",
            "--refresh cannot be combined with --continue. Refresh once on the first request, then continue that snapshot without --refresh.",
        )
        .with_hint("airk search <query> --in <folder> --refresh"));
    }
    if scope.narrows() {
        return Err(CliFailure::usage(
            "refresh_refused",
            "--refresh refreshes whole folders and cannot be combined with --path, --repo or --exclude-path. Refresh the folder first, then read with locations.",
        )
        .with_hint("airk index refresh --in <folder> --wait"));
    }
    Ok(())
}

/// `--select 1,4`: distinct one-based positions within the page size.
pub fn parse_select(value: &str, page: usize) -> Result<Vec<usize>, CliFailure> {
    let invalid = || {
        CliFailure::usage(
            "invalid_select",
            &format!("--select must list distinct positions from 1 to {page} on this page, separated by commas."),
        )
        .with_hint("airk search <query> --markdown --select 1,4")
    };
    let mut positions = Vec::new();
    for part in value.split(',') {
        let part = part.trim();
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid());
        }
        let position: usize = part.parse().map_err(|_| invalid())?;
        if position == 0 || position > page || positions.contains(&position) {
            return Err(invalid());
        }
        positions.push(position);
    }
    positions.sort_unstable();
    Ok(positions)
}

/// Check selected positions against the page the service returned.
pub fn select_on_page(positions: &[usize], returned: usize) -> Result<(), CliFailure> {
    match positions.iter().find(|position| **position > returned) {
        Some(position) => Err(CliFailure::usage(
            "invalid_select",
            &format!("--select names position {position}, but this page has {returned} results."),
        )
        .with_hint("airk search <query> --markdown --select 1")),
        None => Ok(()),
    }
}

/// A whole number with a unit, more than zero and at most `limit`.
fn duration(value: &str, limit: Duration) -> Option<Duration> {
    let split = value.find(|character: char| !character.is_ascii_digit())?;
    let (number, unit) = value.split_at(split);
    let amount: u64 = number.parse().ok()?;
    let duration = match unit {
        "ms" => Duration::from_millis(amount),
        "s" => Duration::from_secs(amount),
        "m" => Duration::from_secs(amount.checked_mul(60)?),
        "h" => Duration::from_secs(amount.checked_mul(3600)?),
        _ => return None,
    };
    (!duration.is_zero() && duration <= limit).then_some(duration)
}

/// `--timeout` of a read: a whole number of ms, s or m, more than zero and at
/// most 120s.
pub fn parse_timeout(value: &str) -> Result<Duration, CliFailure> {
    duration(value, super::batch::BATCH_DEADLINE).ok_or_else(|| {
        CliFailure::usage(
            "invalid_argument",
            "--timeout must be a whole number of ms, s or m, more than zero and at most 120s.",
        )
        .with_hint("airk search <query> --timeout 30s")
    })
}

/// The longest wait of one management command.
const MAX_WAIT: Duration = Duration::from_secs(24 * 3600);

/// `--timeout` of a command that waits for a job: at most a day.
pub fn parse_wait(value: &str) -> Result<Duration, CliFailure> {
    duration(value, MAX_WAIT).ok_or_else(|| {
        CliFailure::usage(
            "invalid_argument",
            "--timeout must be a whole number of ms, s, m or h, more than zero and at most 24h.",
        )
        .with_hint("airk job wait <job-id> --timeout 30m")
    })
}

// SPDX-License-Identifier: Apache-2.0
//! The evidence reads of `airk` (split step 3a.2c): Clap arguments and the
//! argument-to-tool mapping, ported verbatim from the pre-split `airk` by
//! `scripts/dev/split_3a2c_port_evidence.py` (unformatted: `#[rustfmt::skip]`).
//! Do not edit by hand; edit the script's inputs or its reviewed EDITS and
//! re-run it. Each command becomes one M3 `ToolsCall` with the returned tool
//! name and arguments.
use anyhow::{Context, Result, ensure};
use clap::{Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

#[derive(clap::Args, Default, serde::Serialize)]
pub struct EvidenceOptions {
    #[arg(long)]
    revision: Option<airk_core::identity::RevisionToken>,
    #[arg(long)]
    if_evidence: Option<airk_core::identity::Sha256Digest>,
    #[arg(long)]
    follow_moves: bool,
    #[arg(long)]
    known_hash: Option<airk_core::identity::Sha256Digest>,
    #[arg(long)]
    artifact_id: Option<airk_core::identity::ArtifactId>,
}

#[derive(clap::Args, Default)]
pub struct ReplyOptions {
    /// Lean/Rich reply projection; independent of retained indexing detail.
    #[arg(long,value_parser=airk_core::reply::ReplyDetail::ALL.map(|value|value.as_str()))]
    pub(crate) reply_detail: Option<String>,
}

#[derive(clap::Args, Default, serde::Serialize)]
pub struct VerificationOptions {
    /// Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking.
    #[arg(long, value_parser = ["off", "report", "require"])]
    #[serde(skip_serializing_if = "Option::is_none")]
    verification: Option<String>,
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=256))]
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_max_sources: Option<u64>,
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=1073741824))]
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_max_bytes: Option<u64>,
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=120000))]
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_deadline_ms: Option<u64>,
}

#[derive(clap::Args, Default, serde::Serialize)]
pub struct SearchFilters {
    /// Exact indexed extraction-language label; not a filename-extension filter.
    #[arg(long)]
    language: Option<String>,
    /// Indexed evidence classification; unknown includes unclassified extraction.
    #[arg(long, value_parser = ["code", "document", "configuration", "unknown"])]
    evidence_kind: Option<String>,
    /// Exclude one literal collection-relative prefix from this query only.
    #[arg(long)]
    exclude_path_prefix: Option<String>,
}

#[derive(clap::Args, Default, serde::Serialize)]
pub struct NameMatchOptions {
    /// Default exact lookup; suffix/contains match simple or qualified names case-sensitively.
    #[arg(long, value_parser = ["exact", "suffix", "contains"], requires = "name")]
    name_match: Option<String>,
    /// Request qualified match counts; a bounded partial scan can report an unknown total.
    #[arg(long)]
    include_count: bool,
}

#[derive(clap::Args, Default, serde::Serialize)]
pub struct ReferenceOptions {
    #[command(flatten)]
    #[serde(flatten)]
    filters: SearchFilters,
    /// Continue one exact publication with identical identifier, filters and ordering.
    #[arg(long)]
    cursor: Option<String>,
    /// Omit for the legacy response; paged index order uses stable IDs, with path/code_first alternatives.
    #[arg(long, value_parser = ["index", "path", "code_first"])]
    order: Option<String>,
    /// Summarize returned page records by file; bounded metadata is additional to the text-byte budget.
    #[arg(long)]
    include_files: bool,
    /// Request candidate-scoped counts; the whole-query total remains unknown.
    #[arg(long)]
    include_count: bool,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SearchMode {
    Lexical,
    Vector,
    Hybrid,
}

/// The fifteen evidence reads, as `airk` declared them.
#[derive(Subcommand)]
pub enum EvidenceCommand {
    /// Plan, and with --execute run, a multi-step read-only evidence request.
    ///
    /// Give a natural-language request as the TEXT argument, or a structured plan with --request FILE ('-' for stdin).
    /// Without --execute it only prints the plan; same contract as the MCP `parse` tool. Never writes sources.
    Parse {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        text: Option<String>,
        #[arg(long)]
        execute: bool,
        /// Structured request file; '-' reads bounded JSON from stdin.
        #[arg(long, conflicts_with = "text")]
        request: Option<PathBuf>,
        #[arg(long, default_value = "")]
        path_prefix: String,
    },
    /// Inspect code facts and signatures with exact default name matching and bounded continuation.
    CodeFacts {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        #[command(flatten)]
        matching: NameMatchOptions,
        /// False includes rich facts and durable IDs; independent of response mode.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        compact: Option<bool>,
        /// Continue the same revision-bound discovery with unchanged filters.
        #[arg(long)]
        cursor: Option<String>,
        /// Durable symbol key from indexed continuity evidence; excludes textual filters.
        #[arg(long, conflicts_with_all = ["name", "kind", "language", "path_prefix", "cursor", "name_match", "include_count", "path", "start_line", "end_line", "minimal"])]
        symbol_key: Option<airk_core::identity::SymbolKey>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        language: Option<String>,
        #[arg(long, default_value = "")]
        path_prefix: String,
        /// Exact indexed file path; takes precedence over --path-prefix.
        #[arg(long)]
        path: Option<String>,
        /// First line (1-based, inclusive) of a range in --path; facts whose lines overlap it match.
        #[arg(long, requires_all = ["end_line", "path"])]
        start_line: Option<usize>,
        /// Last line (1-based, inclusive) of the --path range.
        #[arg(long, requires_all = ["start_line", "path"])]
        end_line: Option<usize>,
        /// Minimal rows with their enclosing scope; path, hash and provenance once per file.
        #[arg(long)]
        minimal: bool,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// Follow indexed relationships of a symbol in --direction, optionally of one --kind, up to --hops levels.
    Relationships {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        symbol: String,
        #[arg(long, default_value = "incoming")]
        direction: String,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long, default_value = "")]
        path_prefix: String,
        #[arg(long, default_value_t = 1)]
        hops: usize,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// The tests that cover an indexed file, or one symbol it defines, and the command that runs
    /// only those (`airk_covering_tests`). Static reading; runs nothing.
    Tests {
        #[command(flatten)]
        reply: ReplyOptions,
        /// Collection-relative indexed path of the code under test.
        path: String,
        /// One name the file defines, to narrow the links to that symbol.
        #[arg(long)]
        symbol: Option<String>,
    },
    /// Where a name or phrase is in the indexed code: definitions, then uses, then text
    /// (`find_code`), each with the range of its enclosing definition and the file's role.
    Find {
        #[command(flatten)]
        reply: ReplyOptions,
        /// A name, a dotted name, or a phrase.
        #[arg(required_unless_present_any = ["args", "args_file"], conflicts_with_all = ["args", "args_file"])]
        query: Option<String>,
        #[command(flatten)]
        input: ReadInput,
        /// Only definition, uses or text.
        #[arg(long)]
        kind: Option<String>,
        /// Indexed path prefix to look under.
        #[arg(long)]
        path: Option<String>,
        /// Locations to return (default and maximum from the agent settings).
        #[arg(long)]
        limit: Option<usize>,
        /// Add each definition's syntax kind and signature.
        #[arg(long)]
        detail: bool,
    },
    /// Read one indexed document with its original location and current revision.
    ReadDocument {
        /// Exact indexed document path.
        #[arg(required_unless_present_any = ["args", "args_file"], conflicts_with_all = ["args", "args_file"])]
        path: Option<String>,
        #[command(flatten)]
        input: ReadInput,
        /// Narrow the admitted scope to one index by ID or unambiguous name.
        #[arg(long)]
        document_index: Option<String>,
        #[arg(long)]
        section: Option<String>,
        #[arg(long)]
        page: Option<usize>,
        #[arg(long)]
        sheet: Option<String>,
        /// A1 cell or inclusive range within --sheet.
        #[arg(long)]
        range: Option<String>,
        #[arg(long)]
        phrase: Option<String>,
        #[arg(long)]
        detail: bool,
        #[arg(long)]
        continuation: Option<String>,
    },
    /// What belongs with a target or a described change (`related_code`): definition, callers,
    /// callees, configuration and documents, each with a role and a reason, then covering tests.
    Related {
        #[command(flatten)]
        reply: ReplyOptions,
        /// A path, a path:line, or a symbol.
        #[arg(required_unless_present_any = ["change", "args", "args_file"], conflicts_with_all = ["change", "args", "args_file"])]
        target: Option<String>,
        #[command(flatten)]
        input: ReadInput,
        /// One or two sentences saying what is to be changed.
        #[arg(long)]
        change: Option<String>,
        /// change (default) or trace: the call path in order.
        #[arg(long)]
        purpose: Option<String>,
        /// Milliseconds the call may take (default and maximum from the agent settings).
        #[arg(long)]
        deadline_ms: Option<u64>,
        #[arg(long)]
        detail: bool,
    },
    /// Request the indexed repository map (`airk_session_map`). Enable tools.map.enabled in Agent settings.
    Map {
        #[command(flatten)]
        reply: ReplyOptions,
        /// Choose the full map or focus it on components or testing.
        #[arg(long)]
        focus: Option<String>,
    },
    /// Search indexed evidence; results carry file, line and revision citations.
    ///
    /// Without --mode the saved search policy applies. Eligible policies can return
    /// lexical matches during helper outages; execution reports the served mode and
    /// semantic incompleteness. Explicit vector/hybrid and saved RequireComplete refuse
    /// helper outages. Hybrid can still serve lexical evidence during a pending index
    /// upgrade, with that separate limitation disclosed. --mode lexical uses normalized
    /// AND terms: punctuation and quotation marks separate terms; quotes do not enable
    /// phrase matching. Lexical order is stable index identity, not relevance.
    Search {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        #[command(flatten)]
        filters: SearchFilters,
        #[arg(required_unless_present_any = ["args", "args_file"], conflicts_with_all = ["args", "args_file"])]
        query: Option<String>,
        #[command(flatten)]
        input: ReadInput,
        #[arg(long, value_enum, conflicts_with = "semantic")]
        mode: Option<SearchMode>,
        /// Use the configured local embedding model and disk-backed vector graph.
        #[arg(long)]
        semantic: bool,
        #[arg(long)]
        path_prefix: Option<String>,
        /// Search only this exact indexed file in the selected project and index.
        #[arg(long)]
        exact_path: Option<String>,
        /// Search only this canonical source root in the selection.
        #[arg(long)]
        source_root_id: Option<String>,
        /// Maximum number of results. Omit to let Search choose the count.
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// List indexed files under an optional path prefix, with continuation cursors.
    Files {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        /// Continue the same revision-bound discovery with unchanged filters.
        #[arg(long)]
        cursor: Option<String>,
        #[arg(default_value = "")]
        prefix: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// Read an indexed file's lines (--start-line/--end-line) from the published revision, with a citation.
    Read {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        #[command(flatten)]
        evidence: EvidenceOptions,
        path: String,
        #[arg(long)]
        start_line: usize,
        #[arg(long)]
        end_line: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// Show what the index knows about one file: language, size, extraction method and parse status.
    Info {
        #[arg(long,help=airk_core::native_reads::FILE_INFO_PROFILE_FAMILIES_HELP)]
        include_profile_families: bool,
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        path: String,
        #[command(flatten)]
        evidence: EvidenceOptions,
    },
    /// Read one indexed file's structure in file order; this returns evidence, not an Explorer page proposal.
    Outline {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        /// Continue the same revision-bound discovery with unchanged filters.
        #[arg(long)]
        cursor: Option<String>,
        /// Return minimal names/kinds/lines/signatures with shared original file/provenance bindings.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        compact: Option<bool>,
        #[command(flatten)]
        evidence: EvidenceOptions,
        path: String,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// Find definitions by exact name by default; use --name-match for suffix/contains variants.
    Symbol {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        #[command(flatten)]
        matching: NameMatchOptions,
        /// False includes rich facts and durable IDs; independent of response mode.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        compact: Option<bool>,
        /// Continue the same revision-bound discovery with unchanged filters.
        #[arg(long)]
        cursor: Option<String>,
        name: String,
        #[arg(long)]
        language: Option<String>,
        #[arg(long, default_value = "")]
        path_prefix: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// List import and dependency statements found under a path prefix.
    Imports {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        /// False includes rich facts and durable IDs; independent of response mode.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        compact: Option<bool>,
        /// Continue the same revision-bound discovery with unchanged filters.
        #[arg(long)]
        cursor: Option<String>,
        #[arg(default_value = "")]
        path_prefix: String,
    },
    /// List document facts (requirements, dates, decisions, features) extracted from indexed documents.
    Facts {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        /// False includes rich facts and durable IDs; independent of response mode.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        compact: Option<bool>,
        /// Continue the same revision-bound discovery with unchanged filters.
        #[arg(long)]
        cursor: Option<String>,
        /// Durable document key; excludes textual filters.
        #[arg(long, conflicts_with_all = ["name", "kind", "path_prefix", "cursor"])]
        document_key: Option<airk_core::identity::DocumentKey>,
        #[arg(default_value = "")]
        path_prefix: String,
        #[arg(long)]
        name: Option<String>,
        /// Exact document fact category, such as requirement, date, architecture or feature.
        #[arg(long)]
        kind: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// Find exact-case textual identifier uses; these are candidates, not resolved language references.
    Refs {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        #[command(flatten)]
        options: ReferenceOptions,
        name: String,
        #[arg(long, default_value = "")]
        path_prefix: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
    /// Read lines around --line in a file (--before/--after), with a citation.
    Context {
        #[command(flatten)]
        verification: VerificationOptions,
        #[command(flatten)]
        reply: ReplyOptions,
        #[command(flatten)]
        evidence: EvidenceOptions,
        path: String,
        line: usize,
        #[arg(long, default_value_t = airk_core::native_reads::CONTEXT_RADIUS_DEFAULT)]
        before: usize,
        #[arg(long, default_value_t = airk_core::native_reads::CONTEXT_RADIUS_DEFAULT)]
        after: usize,
        #[arg(long, default_value_t = 8192)]
        max_bytes: usize,
    },
}

fn evidence(mut value: Value, evidence: EvidenceOptions) -> Result<Value> {
    value
        .as_object_mut()
        .context("tool arguments missing")?
        .extend(
            serde_json::to_value(evidence)?
                .as_object()
                .context("evidence options missing")?
                .clone(),
        );
    Ok(value)
}
fn query_options(mut value: Value, options: impl serde::Serialize) -> Result<Value> {
    let options = serde_json::to_value(options)?;
    value
        .as_object_mut()
        .context("query arguments must be an object")?
        .extend(
            options
                .as_object()
                .context("query options must be an object")?
                .iter()
                .filter(|(_, value)| !value.is_null() && **value != Value::Bool(false))
                .map(|(name, value)| (name.clone(), value.clone())),
        );
    Ok(value)
}
/// Drop absent options and false switches, so a call sends only what was given.
fn only_given(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(_, value)| !value.is_null() && *value != Value::Bool(false))
                .collect(),
        ),
        other => other,
    }
}

/// The tool and arguments one evidence read sends.
pub fn query(command: EvidenceCommand) -> Result<(&'static str, Value)> {
    let reply_detail = match &command {
        EvidenceCommand::ReadDocument { .. } => None,
        EvidenceCommand::Tests { reply, .. }
        | EvidenceCommand::Find { reply, .. }
        | EvidenceCommand::Related { reply, .. }
        | EvidenceCommand::Map { reply, .. }
        | EvidenceCommand::Parse { reply, .. }
        | EvidenceCommand::CodeFacts { reply, .. }
        | EvidenceCommand::Search { reply, .. }
        | EvidenceCommand::Files { reply, .. }
        | EvidenceCommand::Read { reply, .. }
        | EvidenceCommand::Outline { reply, .. }
        | EvidenceCommand::Symbol { reply, .. }
        | EvidenceCommand::Imports { reply, .. }
        | EvidenceCommand::Facts { reply, .. }
        | EvidenceCommand::Info { reply, .. }
        | EvidenceCommand::Refs { reply, .. }
        | EvidenceCommand::Context { reply, .. }
        | EvidenceCommand::Relationships { reply, .. } => reply.reply_detail.clone(),
    };
    let verification = match &command {
        EvidenceCommand::Parse { verification, .. }
        | EvidenceCommand::CodeFacts { verification, .. }
        | EvidenceCommand::Search { verification, .. }
        | EvidenceCommand::Files { verification, .. }
        | EvidenceCommand::Read { verification, .. }
        | EvidenceCommand::Outline { verification, .. }
        | EvidenceCommand::Symbol { verification, .. }
        | EvidenceCommand::Imports { verification, .. }
        | EvidenceCommand::Facts { verification, .. }
        | EvidenceCommand::Info { verification, .. }
        | EvidenceCommand::Refs { verification, .. }
        | EvidenceCommand::Context { verification, .. }
        | EvidenceCommand::Relationships { verification, .. } => {
            serde_json::to_value(verification)?
        }
        _ => json!({}),
    };
    let (tool, mut value) = match command {
        // Phase 5.1: the agent facts for people, the same reads the agent tools and hooks make.
        EvidenceCommand::Tests { path, symbol, .. } => (
            "airk_covering_tests",
            only_given(json!({"path": path, "symbol": symbol})),
        ),
        EvidenceCommand::Find {
            query,
            kind,
            path,
            limit,
            detail,
            ..
        } => (
            "airk_find_code",
            only_given(
                json!({"query": query, "kind": kind, "path": path, "limit": limit, "detail": detail}),
            ),
        ),
        EvidenceCommand::ReadDocument {
            path,
            document_index,
            section,
            page,
            sheet,
            range,
            phrase,
            detail,
            continuation,
            ..
        } => (
            "airk_read_document",
            only_given(
                json!({"path": path, "index": document_index, "section": section,
                "page": page, "sheet": sheet, "range": range, "phrase": phrase,
                "detail": detail, "continuation": continuation}),
            ),
        ),
        EvidenceCommand::Related {
            target,
            change,
            purpose,
            deadline_ms,
            detail,
            ..
        } => (
            "airk_related_code",
            only_given(
                json!({"target": target, "change": change, "purpose": purpose,
                "deadline_ms": deadline_ms, "detail": detail}),
            ),
        ),
        EvidenceCommand::Map { focus, .. } => {
            ("airk_session_map", only_given(json!({"focus": focus})))
        }
        EvidenceCommand::Parse {
            text,
            execute,
            request,
            path_prefix,
            ..
        } => {
            let mut value: Value = if let Some(path) = request {
                let mut bytes = Vec::new();
                if path == Path::new("-") {
                    std::io::stdin().take(32769).read_to_end(&mut bytes)?;
                } else {
                    std::fs::File::open(path)?
                        .take(32769)
                        .read_to_end(&mut bytes)?;
                }
                ensure!(bytes.len() <= 32768, "parse request exceeds 32 KiB");
                serde_json::from_slice(&bytes)?
            } else {
                json!({"schema":"airk.parse.request/1","text":text.context("provide text or --request")?,"mode":if execute {"execute"} else {"prepare"},"path_prefix":path_prefix})
            };
            if execute {
                value
                    .as_object_mut()
                    .context("parse request must be an object")?
                    .insert("mode".into(), json!("execute"));
            }
            if !path_prefix.is_empty() {
                value
                    .as_object_mut()
                    .context("parse request must be an object")?
                    .insert("path_prefix".into(), json!(path_prefix));
            }
            ("airk_parse", value)
        }
        EvidenceCommand::Search {
            exact_path,
            source_root_id,
            filters,
            query,
            mode,
            semantic,
            path_prefix,
            limit,
            max_bytes,
            ..
        } => {
            let mode = if semantic {
                Some("vector")
            } else {
                mode.map(|mode| match mode {
                    SearchMode::Lexical => "lexical",
                    SearchMode::Vector => "vector",
                    SearchMode::Hybrid => "hybrid",
                })
            };
            let mut arguments =
                json!({"query":query,"mode":mode,"path_prefix":path_prefix,"max_bytes":max_bytes});
            if let Some(limit) = limit {
                arguments["limit"] = json!(limit);
            }
            if let Some(path) = exact_path {
                arguments["exact_path"] = json!(path);
            }
            if let Some(root) = source_root_id {
                arguments["source_root_id"] = json!(root);
            }
            ("airk_search", query_options(arguments, filters)?)
        }
        EvidenceCommand::Files {
            cursor,
            prefix,
            limit,
            max_bytes,
            ..
        } => (
            "airk_list_files",
            json!({"cursor":cursor,"prefix":prefix,"limit":limit,"max_bytes":max_bytes}),
        ),
        EvidenceCommand::Read {
            evidence: options,
            path,
            start_line,
            end_line,
            max_bytes,
            ..
        } => (
            "airk_read_file",
            evidence(
                json!({"path":path,"start_line":start_line,"end_line":end_line,"max_bytes":max_bytes}),
                options,
            )?,
        ),
        EvidenceCommand::Info {
            path,
            include_profile_families,
            evidence: options,
            ..
        } => {
            let mut arguments = json!({"path":path});
            if include_profile_families {
                arguments["include_profile_families"] = json!(true);
            }
            ("airk_file_info", evidence(arguments, options)?)
        }
        EvidenceCommand::Outline {
            cursor,
            compact,
            evidence: options,
            path,
            limit,
            max_bytes,
            ..
        } => (
            "airk_outline",
            evidence(
                json!({"path":path,"cursor":cursor,"compact":compact,"limit":limit,"max_bytes":max_bytes}),
                options,
            )?,
        ),
        EvidenceCommand::Symbol {
            matching,
            compact,
            cursor,
            name,
            language,
            path_prefix,
            limit,
            max_bytes,
            ..
        } => (
            "airk_symbols",
            query_options(
                json!({"compact":compact,"cursor":cursor,"name":name,"language":language,"path_prefix":path_prefix,"limit":limit,"max_bytes":max_bytes}),
                matching,
            )?,
        ),
        EvidenceCommand::Imports {
            compact,
            cursor,
            path_prefix,
            ..
        } => (
            "airk_imports",
            json!({"compact":compact,"cursor":cursor,"path_prefix":path_prefix}),
        ),
        EvidenceCommand::Facts {
            compact,
            cursor,
            document_key,
            path_prefix,
            name,
            kind,
            limit,
            max_bytes,
            ..
        } => (
            "airk_document_facts",
            json!({"compact":compact,"cursor":cursor,"document_key":document_key,"path_prefix":path_prefix,"name":name,"kind":kind,"limit":limit,"max_bytes":max_bytes}),
        ),
        EvidenceCommand::CodeFacts {
            matching,
            compact,
            cursor,
            symbol_key,
            path_prefix,
            name,
            kind,
            language,
            path,
            start_line,
            end_line,
            minimal,
            limit,
            max_bytes,
            ..
        } => {
            let mut arguments = json!({"compact":compact,"cursor":cursor,"symbol_key":symbol_key,"path_prefix":path_prefix,"name":name,"kind":kind,"language":language,"limit":limit,"max_bytes":max_bytes});
            // Only given options are sent, so earlier requests keep their bytes.
            for (key, value) in [
                ("path", path.map(Value::from)),
                ("start_line", start_line.map(Value::from)),
                ("end_line", end_line.map(Value::from)),
                ("minimal", minimal.then_some(Value::Bool(true))),
            ] {
                if let Some(value) = value {
                    arguments[key] = value;
                }
            }
            ("airk_code_facts", query_options(arguments, matching)?)
        }
        EvidenceCommand::Relationships {
            symbol,
            direction,
            kind,
            path_prefix,
            hops,
            limit,
            max_bytes,
            ..
        } => (
            "airk_relationships",
            json!({"symbol":symbol,"direction":direction,"kind":kind,"path_prefix":path_prefix,"hops":hops,"limit":limit,"max_bytes":max_bytes}),
        ),
        EvidenceCommand::Refs {
            options,
            name,
            path_prefix,
            limit,
            max_bytes,
            ..
        } => (
            "airk_references",
            query_options(
                json!({"name":name,"path_prefix":path_prefix,"limit":limit,"max_bytes":max_bytes}),
                options,
            )?,
        ),
        EvidenceCommand::Context {
            evidence: options,
            path,
            line,
            before,
            after,
            max_bytes,
            ..
        } => (
            "airk_context",
            evidence(
                json!({"path":path,"line":line,"before":before,"after":after,"max_bytes":max_bytes}),
                options,
            )?,
        ),
    };
    if let Some(detail) = reply_detail {
        if let Some(existing) = value.get("reply_detail").filter(|value| !value.is_null()) {
            ensure!(
                existing == &json!(detail),
                "--reply-detail conflicts with the request's reply_detail"
            );
        }
        value
            .as_object_mut()
            .context("read arguments must be an object")?
            .insert("reply_detail".into(), json!(detail));
    }
    for (key, selected) in verification
        .as_object()
        .context("verification flags must be an object")?
    {
        if let Some(existing) = value.get(key) {
            ensure!(
                existing == selected,
                "verification flag conflicts with request field {key}"
            );
        }
        value
            .as_object_mut()
            .context("read arguments must be an object")?
            .insert(key.clone(), selected.clone());
    }
    let controls: airk_core::verification::VerificationControls =
        serde_json::from_value(Value::Object(
            value
                .as_object()
                .context("read arguments must be an object")?
                .iter()
                .filter(|(key, _)| {
                    matches!(
                        key.as_str(),
                        "verification"
                            | "verification_max_sources"
                            | "verification_max_bytes"
                            | "verification_deadline_ms"
                    )
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ))?;
    controls.resolve()?;
    // A combined continuation is sent only when the caller supplies a cursor.
    if matches!(
        tool,
        "airk_list_files"
            | "airk_outline"
            | "airk_symbols"
            | "airk_imports"
            | "airk_document_facts"
            | "airk_code_facts"
            | "airk_references"
    ) && let Some(args) = value.as_object_mut()
        && args.get("cursor").is_some_and(Value::is_null)
    {
        args.remove("cursor");
    }
    Ok((tool, value))
}

#[derive(clap::Args, Default)]
pub(crate) struct ReadInput {
    /// Native JSON argument object, up to 64 KiB.
    #[arg(long, conflicts_with = "args_file")]
    pub args: Option<String>,
    /// Read the native JSON argument object from a regular file.
    #[arg(long)]
    pub args_file: Option<std::path::PathBuf>,
    #[command(flatten)]
    pub scope: ReadScope,
}

#[derive(clap::Args, Default)]
pub(crate) struct ReadScope {
    /// Read a whole index by name or ID (repeatable).
    #[arg(long = "index")]
    pub indexes: Vec<String>,
    /// Read an index set by name or ID (repeatable).
    #[arg(long = "set")]
    pub sets: Vec<String>,
    /// Read the saved scope of this absolute workspace folder.
    #[arg(long)]
    pub workspace: Option<String>,
}

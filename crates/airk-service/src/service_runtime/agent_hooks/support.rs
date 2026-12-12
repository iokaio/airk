// SPDX-License-Identifier: Apache-2.0
//! N26, decision A39: audience-approved, version-fitted sources before a support answer is drafted.
//!
//! After an explicit `draft_support_answer` request naming one product version and a completed
//! read of a Markdown document, the document read and at most six more Markdown files that the
//! index returns for the request's first search term are classified by a closed rule set:
//!
//! - **internal**: a `design` or `internal` directory, or a path segment containing `ledger`;
//! - **public**: a `guides` directory, `docs/api/` or a README without front matter, or a
//!   front-matter block containing only the plain field `audience: public`;
//! - anything else without front matter is unknown and is neither cited nor counted.
//!
//! Internal paths take precedence. Every other front-matter block refuses the resolution.
//! Index hits that are internal by path are excluded before candidate selection.
//! More than six remaining candidates refuse. The output reports only the count of excluded
//! internal notes.
//!
//! In public documents, the cited lines are the returned lines of the read (or, in the other
//! files, lines with the search term) that mention the term, or carry a version marker when no
//! term is known. A version marker is a dotted version written with a `v` prefix or directly after
//! `version`, `release`, `since`, `from`, `until` or `before`; an incidental number such as a delay
//! of `2.4 seconds` is not a marker. A line uses its own markers, else those of its nearest
//! enclosing heading, found in the same pass over live Markdown spans. Fenced, quoted and indented
//! lines are not evidence. One marker, or a
//! complete since/until interval, decides whether the line applies to the requested version; any
//! other combination, or a prerelease suffix, refuses the whole resolution.
//!
//! Reads use the shared rooted evidence reader (A64), and every cited file is reverified before
//! admission. Output holds guarded paths, lines, version numbers and closed labels, never prose.

use super::budget::{Resolution, ScanBudget, ScanLimits, checked_u64};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{has_term, heading};
use super::evidence::{Evidence, ReadLimits};
use super::render::{
    CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::text::{OperandKind, TextFormat, structural_spans};
use super::{
    Context, HookReason, HookReply, Wording, admit_after_read, generated, read_within, tool_reply,
};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings, tools::FIND_SCHEMA};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tokio::time::Instant;

const MAX_EXTRA_DOCS: usize = 6;
/// Cited public lines one delivery may list; more is refused rather than cut.
const MAX_LINES: usize = 8;
const SEARCH_LIMIT: usize = 32;
/// Front-matter lines inspected before the block must have closed.
const MAX_FRONT_MATTER: usize = 64;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 1 + MAX_EXTRA_DOCS,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: 1024 * 1024,
};
/// Lines scanned across all documents, and the bytes read.
const SCAN: ScanLimits = ScanLimits {
    matches: 64 * 1024,
    bytes: 1024 * 1024,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Audience {
    Public,
    Internal,
    Unknown,
}

/// A leading block is public only when its sole field is the exact plain
/// declaration. Any other shape could hide an audience key.
fn front_matter(text: &str) -> Result<Option<Audience>, ()> {
    let mut lines = text.lines();
    let first = lines.by_ref().map(str::trim).find(|line| !line.is_empty());
    if first != Some("---") {
        if first.is_some_and(|line| {
            ["\u{feff}", "---", "+++", ";;;"]
                .iter()
                .any(|&prefix| line.starts_with(prefix))
        }) {
            return Err(());
        }
        return Ok(None);
    }

    let mut body = lines
        .take(MAX_FRONT_MATTER)
        .filter(|line| !line.trim().is_empty());
    match (body.next(), body.next()) {
        (Some("audience: public"), Some("---")) => Ok(Some(Audience::Public)),
        _ => Err(()),
    }
}

/// Internal by path alone: decidable before any read, so it precedes candidate selection.
fn internal_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let segments: Vec<&str> = lower.split('/').collect();
    let directories = segments.split_last().map_or(&[][..], |(_, dirs)| dirs);
    directories
        .iter()
        .any(|d| matches!(*d, "design" | "internal"))
        || segments.iter().any(|s| s.contains("ledger"))
}

/// A read-me leaf, by its conventional stem and Markdown extension.
fn public_readme(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(stem, extension)| stem == "readme" && extension == "md")
}

fn audience(path: &str, text: &str) -> Option<Audience> {
    // The shared parser refuses ambiguous headers. An absent header is not public by itself:
    // only the exact sole field below, or a public path, admits the document.
    if super::frontmatter::audience(text) == super::frontmatter::Audience::Refuse {
        return None;
    }
    let marked = front_matter(text).ok()?;
    if internal_path(path) {
        return Some(Audience::Internal);
    }
    let lower = path.to_ascii_lowercase();
    let segments: Vec<&str> = lower.split('/').collect();
    let (file, directories) = segments.split_last().unwrap_or((&"", &[]));
    if marked == Some(Audience::Public)
        || directories.contains(&"guides")
        || directories.windows(2).any(|pair| pair == ["docs", "api"])
        || public_readme(file)
    {
        return Some(Audience::Public);
    }
    Some(Audience::Unknown)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Version(Vec<u64>);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        const MAX_VERSION_BYTES: usize = 3 * 4 + 2;
        if text.len() > MAX_VERSION_BYTES {
            return None;
        }
        let parts: Vec<&str> = text.split('.').collect();
        if !(2..=3).contains(&parts.len())
            || parts
                .iter()
                .any(|p| !(1..=4).contains(&p.len()) || !p.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        let mut numbers = Vec::with_capacity(parts.len());
        for part in parts {
            numbers.push(checked_u64(part)?);
        }
        Some(Self(numbers))
    }

    fn text(&self) -> String {
        self.0
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }

    /// One version names the other when the shorter's parts are the longer's leading parts.
    fn names(&self, other: &Self) -> bool {
        self.0.iter().zip(&other.0).all(|(a, b)| a == b)
    }

    fn order(&self, other: &Self) -> Ordering {
        (0..3)
            .map(|i| {
                self.0
                    .get(i)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&other.0.get(i).copied().unwrap_or(0))
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    At,
    Since,
    Until,
    Before,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Marker {
    relation: Relation,
    version: Version,
}

impl Marker {
    fn applies(&self, requested: &Version) -> bool {
        let same = self.version.names(requested);
        match self.relation {
            Relation::At => same,
            Relation::Since => same || requested.order(&self.version).is_gt(),
            Relation::Until => same || requested.order(&self.version).is_lt(),
            Relation::Before => !same && requested.order(&self.version).is_lt(),
        }
    }

    fn word(&self) -> &'static str {
        match self.relation {
            Relation::At => "",
            Relation::Since => "since ",
            Relation::Until => "until ",
            Relation::Before => "before ",
        }
    }
}

/// A line's version constraint: one marker or a complete since/until interval.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Constraint {
    One(Marker),
    Between(Marker, Marker),
}

impl Constraint {
    fn applies(&self, requested: &Version) -> bool {
        match self {
            Self::One(marker) => marker.applies(requested),
            Self::Between(low, high) => low.applies(requested) && high.applies(requested),
        }
    }

    /// The version a non-applying line describes: the single marker, or the interval's start.
    fn described(&self) -> &Version {
        match self {
            Self::One(marker) | Self::Between(marker, _) => &marker.version,
        }
    }
}

/// The alphabetic word that ends just before byte `at`, lowercased, after any whitespace. Only
/// that word is copied, so a long line is scanned in linear time.
fn word_before(line: &str, at: usize, scan: &ScanBudget<'_>) -> Result<String, ()> {
    scan.checkpoint().map_err(|_| ())?;
    let bytes = line.as_bytes();
    let mut end = at;
    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
        scan.checkpoint().map_err(|_| ())?;
        end -= 1;
    }
    let mut start = end;
    while start > 0 && bytes[start - 1].is_ascii_alphabetic() && end - start < 16 {
        scan.checkpoint().map_err(|_| ())?;
        start -= 1;
    }
    Ok(line[start..end].to_ascii_lowercase())
}

/// Markers one line may hold before it is ambiguous: one, or a since/until pair.
const MAX_LINE_MARKERS: usize = 2;

/// The markers on one line; `Err` when a version-looking token is ambiguous (a prerelease suffix),
/// when the line holds more markers than a constraint allows, or when the scan is stopped. Every
/// marker is charged to `scan`, which also checks cancellation inside long lines.
fn markers(line: &str, scan: &ScanBudget<'_>) -> Result<Vec<Marker>, ()> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        scan.checkpoint().map_err(|_| ())?;
        let start = i;
        let prefixed = matches!(bytes[i], b'v' | b'V');
        let digit_start = if prefixed { i + 1 } else { i };
        let boundary = start == 0
            || !(bytes[start - 1].is_ascii_alphanumeric()
                || matches!(bytes[start - 1], b'.' | b'_'));
        if !boundary || !bytes.get(digit_start).is_some_and(u8::is_ascii_digit) {
            i += 1;
            continue;
        }
        let mut end = digit_start;
        while end < bytes.len()
            && (bytes[end].is_ascii_digit()
                || (bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)))
        {
            scan.checkpoint().map_err(|_| ())?;
            end += 1;
        }
        let next = bytes.get(end).copied();
        let trailing = next.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');
        let Some(version) = (!trailing)
            .then(|| Version::parse(&line[digit_start..end]))
            .flatten()
        else {
            i = end.max(start + 1);
            continue;
        };
        let word = word_before(line, start, scan)?;
        let relation = match word.as_str() {
            "since" | "from" => Some(Relation::Since),
            "until" => Some(Relation::Until),
            "before" => Some(Relation::Before),
            "version" | "versions" | "release" | "releases" => Some(Relation::At),
            _ => prefixed.then_some(Relation::At),
        };
        if let Some(relation) = relation {
            let prerelease = matches!(next, Some(b'-' | b'+'))
                && bytes.get(end + 1).is_some_and(u8::is_ascii_alphanumeric);
            if prerelease || out.len() == MAX_LINE_MARKERS {
                return Err(());
            }
            scan.charge_matches(1).map_err(|_| ())?;
            out.push(Marker { relation, version });
        }
        i = end.max(start + 1);
    }
    scan.checkpoint().map_err(|_| ())?;
    Ok(out)
}

/// One marker, a complete interval, nothing, or an ambiguous combination (`Err`).
fn constraint(found: Vec<Marker>) -> Result<Option<Constraint>, ()> {
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(Constraint::One(one.clone()))),
        [low, high]
            if low.relation == Relation::Since
                && matches!(high.relation, Relation::Until | Relation::Before) =>
        {
            Ok(Some(Constraint::Between(low.clone(), high.clone())))
        }
        _ => Err(()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fit {
    Applies,
    Other,
    Unmarked,
}

struct Cited {
    path: String,
    line: u64,
    fit: Fit,
    constraint: Option<Constraint>,
}

/// Each line's live text from the shared structural reader: live prose with each live one-line
/// inline code operand restored between backticks, in source order. Fenced, quoted, indented,
/// commented and hidden text is absent. A reader error means the document is unavailable.
fn live_lines(text: &str, scan: &ScanBudget<'_>) -> Option<BTreeMap<usize, String>> {
    let bytes = text.as_bytes();
    let read = structural_spans(bytes, TextFormat::Markdown, scan).ok()?;
    let base = bytes.as_ptr() as usize;
    let mut pieces: Vec<(usize, usize, &str, bool)> = Vec::new();
    for span in scan.iter(&read.live) {
        let span = span.ok()?;
        pieces.push((
            span.text.as_ptr() as usize - base,
            span.line,
            span.text,
            false,
        ));
    }
    for operand in scan.iter(&read.operands) {
        let operand = operand.ok()?;
        if operand.kind == OperandKind::InlineCode && !operand.text.contains('\n') {
            pieces.push((
                operand.text.as_ptr() as usize - base,
                operand.line,
                operand.text,
                true,
            ));
        }
    }
    pieces.sort_unstable_by_key(|piece| piece.0);
    let mut lines: BTreeMap<usize, String> = BTreeMap::new();
    for piece in scan.iter(&pieces) {
        let (_, line, text, code) = *piece.ok()?;
        let slot = lines.entry(line).or_default();
        if code {
            slot.push('\x60');
            slot.push_str(text);
            slot.push('\x60');
        } else {
            slot.push_str(text);
        }
    }
    Some(lines)
}

/// One pass over live lines: headings set the version scope and chosen content lines are cited.
/// Returns `None` when a chosen line's scope is ambiguous, the line cap is exceeded, the structural
/// read fails, or the scan budget is spent.
fn cite(
    path: &str,
    text: &str,
    chosen: impl Fn(u64, &str) -> bool,
    requested: &Version,
    scan: &ScanBudget<'_>,
    out: &mut Vec<Cited>,
) -> Option<()> {
    let live = live_lines(text, scan)?;
    // Enclosing headings: level and the constraint each declares (`Err` when ambiguous).
    let mut headings: Vec<(usize, Result<Option<Constraint>, ()>)> = Vec::new();
    for item in scan.iter(&live) {
        let (&number, raw) = item.ok()?;
        let index = number.checked_sub(1)?;
        let raw = raw.as_str();
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some((depth, title)) = heading(line) {
            headings.retain(|(level, _)| *level < depth);
            headings.push((depth, markers(title, scan).and_then(constraint)));
            continue;
        }
        if line == "---" || line.chars().all(|c| "|-: ".contains(c)) {
            continue;
        }
        let number = index as u64 + 1;
        if !chosen(number, raw) {
            continue;
        }
        let own = markers(raw, scan).and_then(constraint).ok()?;
        let scoped = match own {
            Some(found) => Some(found),
            None => {
                let mut inherited = None;
                for (_, declared) in headings.iter().rev() {
                    let Ok(declared) = declared else {
                        return None;
                    };
                    if let Some(found) = declared {
                        inherited = Some(found.clone());
                        break;
                    }
                }
                inherited
            }
        };
        let fit = match &scoped {
            Some(found) if found.applies(requested) => Fit::Applies,
            Some(_) => Fit::Other,
            None => Fit::Unmarked,
        };
        out.push(Cited {
            path: path.to_owned(),
            line: number,
            fit,
            constraint: scoped,
        });
        if out.len() > MAX_LINES {
            return None;
        }
    }
    Some(())
}

struct Request<'a> {
    version: &'a str,
    term: Option<&'a str>,
    wording: Wording,
}

/// Every source of one resolution: the read document, the index's other Markdown candidates and
/// the count of hits that are internal by path and were excluded unread.
fn prepare(
    root: &Path,
    request: &Request<'_>,
    returned: &[Observation],
    extra: &[String],
    unread_internal: usize,
    scan: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let requested = Version::parse(request.version)?;
    let term = request.term.map(str::to_ascii_lowercase);
    let mut evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let doc_path = returned
        .iter()
        .find(|o| is_prose(&o.path) && safe_path(&o.path))?
        .path
        .clone();
    let observed: Vec<Observation> = returned
        .iter()
        .filter(|o| o.path == doc_path)
        .cloned()
        .collect();
    let doc = evidence.load(&doc_path).ok()??;
    let seen = generated::observed_lines(&doc, &observed)?;
    let mut documents = vec![(doc_path.clone(), doc)];
    if extra.len() > MAX_EXTRA_DOCS {
        return None;
    }
    for path in extra {
        if *path == doc_path || documents.iter().any(|(known, _)| known == path) {
            continue;
        }
        if !is_prose(path) || !safe_path(path) {
            return None;
        }
        // An unreadable listed file would leave the audience count incomplete.
        let text = evidence.load(path).ok()??;
        documents.push((path.clone(), text));
    }
    let mut cited = Vec::new();
    let mut internal = unread_internal;
    for (index, (path, text)) in documents.iter().enumerate() {
        match audience(path, text)? {
            Audience::Internal => {
                // Public documents are charged by the live-span reader. Count the others once.
                scan.charge_bytes(text.len()).ok()?;
                internal += 1;
            }
            Audience::Unknown => {
                scan.charge_bytes(text.len()).ok()?;
            }
            Audience::Public => {
                let mentions = |line: &str| term.as_deref().is_some_and(|t| has_term(line, t));
                if index == 0 {
                    let chosen = |n: u64, line: &str| {
                        u32::try_from(n).is_ok_and(|n| seen.contains(&n))
                            && if term.is_some() {
                                mentions(line)
                            } else {
                                markers(line, scan).is_ok_and(|m| !m.is_empty())
                            }
                    };
                    cite(path, text, chosen, &requested, scan, &mut cited)?;
                } else if term.is_some() {
                    cite(
                        path,
                        text,
                        |_, line| mentions(line),
                        &requested,
                        scan,
                        &mut cited,
                    )?;
                }
            }
        }
    }
    if !cited.iter().any(|c| c.fit != Fit::Unmarked) {
        return None;
    }
    render(&request.wording, &requested, &cited, internal)?.finish(evidence.verify_cited(root)?)
}

fn version_token(text: &mut FactText, version: &Version) -> Option<()> {
    let value = version.text();
    text.push(&render_token(TokenKind::Value, &value)?)
}

fn render(
    wording: &Wording,
    requested: &Version,
    cited: &[Cited],
    internal: usize,
) -> Option<FactText> {
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let cite = |text: &mut FactText, row: &Cited| -> Option<()> {
        let anchor = LineAnchor {
            first: row.line,
            through: None,
            outside: false,
        };
        text.push(&render_citation(&row.path, Some(anchor), style)?)
    };
    let mut t = FactText::new(wording.max_bytes);
    t.literal("Support sources")?;
    if wording.prefix {
        t.literal(" (AIRK, read from the working folder)")?;
    }
    t.literal(" for version ")?;
    version_token(&mut t, requested)?;
    t.literal(", public documents only:")?;
    for fit in [Fit::Applies, Fit::Other, Fit::Unmarked] {
        for row in cited.iter().filter(|row| row.fit == fit) {
            match (fit, &row.constraint) {
                (Fit::Applies, Some(found)) => {
                    t.literal("\n- applies to ")?;
                    version_token(&mut t, requested)?;
                    t.literal(": ")?;
                    cite(&mut t, row)?;
                    t.literal(" (marker ")?;
                    match found {
                        Constraint::One(marker) => {
                            t.literal(marker.word())?;
                            version_token(&mut t, &marker.version)?;
                        }
                        Constraint::Between(low, high) => {
                            t.literal(low.word())?;
                            version_token(&mut t, &low.version)?;
                            t.literal(" ")?;
                            t.literal(high.word().trim_end())?;
                            t.literal(" ")?;
                            version_token(&mut t, &high.version)?;
                        }
                    }
                    t.literal(").")?;
                }
                (Fit::Other, Some(found)) => {
                    t.literal("\n- describes ")?;
                    version_token(&mut t, found.described())?;
                    t.literal("; not applicable to ")?;
                    version_token(&mut t, requested)?;
                    t.literal(": ")?;
                    cite(&mut t, row)?;
                    t.literal(".")?;
                }
                _ => {
                    t.literal("\n- no version marker: ")?;
                    cite(&mut t, row)?;
                    t.literal(".")?;
                }
            }
        }
    }
    if internal > 0 {
        t.literal("\n- internal note excluded: ")?;
        let count = internal.to_string();
        t.push(&render_token(TokenKind::Value, &count)?)?;
        t.literal(if internal == 1 {
            " document."
        } else {
            " documents."
        })?;
    }
    Some(t)
}

/// The Markdown files, other than the one read, that a text search of the index returned, split
/// into those internal by path (excluded unread) and the remaining candidates. No hit is dropped.
fn indexed_markdown(reply: &Value, read: &str) -> (Vec<String>, usize) {
    let mut found: Vec<String> = Vec::new();
    for path in reply
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("path")?.as_str())
    {
        if path != read
            && is_prose(path)
            && safe_path(path)
            && !found.iter().any(|known| known == path)
        {
            found.push(path.to_owned());
        }
    }
    let internal = found.iter().filter(|path| internal_path(path)).count();
    found.retain(|path| !internal_path(path));
    (found, internal)
}

/// Whether this event may start a lookup: the switch, an open request and a Markdown read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_support_sources
        && requested
        && returned
            .iter()
            .any(|o| is_prose(&o.path) && safe_path(&o.path))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (version, term, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::SupportAnswer, root);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, slot.is_some(), returned)
        {
            return None;
        }
        let slot = slot?;
        let TaskPayload::SupportAnswer { version, term } = slot.payload else {
            return None;
        };
        (version.clone(), term.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        super::budget::FALLBACK_RESERVE,
    ) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let read = returned
        .iter()
        .find(|o| is_prose(&o.path) && safe_path(&o.path))?
        .path
        .clone();
    let (extra, unread_internal) = match &term {
        Some(term) => {
            let mut arguments = Map::new();
            arguments.insert("query".into(), json!(term));
            arguments.insert("kind".into(), json!("text"));
            arguments.insert("limit".into(), json!(SEARCH_LIMIT));
            if let Some(profile) = &cx.profile {
                arguments.insert("assist_profile".into(), json!(profile));
            }
            arguments.insert("assist_hook".into(), json!(false));
            let remaining = cutoff.saturating_duration_since(Instant::now());
            let Ok(Some(response)) = job
                .search(Box::pin(read_within(
                    cx,
                    index,
                    "airk_find_code",
                    arguments,
                    remaining,
                )))
                .await
            else {
                return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
            };
            let Some(reply) = tool_reply(&response, FIND_SCHEMA) else {
                return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
            };
            indexed_markdown(&reply, &read)
        }
        None => (Vec::new(), 0),
    };
    let (root_path, returned) = (PathBuf::from(root), returned.to_vec());
    let wording = cx.wording;
    let (job_version, job_term) = (version, term);
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |scan| {
            let request = Request {
                version: &job_version,
                term: job_term.as_deref(),
                wording,
            };
            prepare(
                &root_path,
                &request,
                &returned,
                &extra,
                unread_internal,
                scan,
            )
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"support-source/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("support:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::SupportAnswer, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;

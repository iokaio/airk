// SPDX-License-Identifier: Apache-2.0
//! N17, decision A31: what a rewrite of a prose span must not lose.
//!
//! After an explicit `edit_prose` request that names exactly one Markdown file, and a completed
//! read of a contiguous, verified range of that file, the lines the read returned are the span about
//! to be edited. Four kinds of item are found inside it, mechanically, outside code fences, inline
//! code spans and HTML comments: defined terms (a backticked name with exactly one definition site
//! of the shared N19 reader, or a table row that lists it as a value, in the same document or, when
//! it has none there, in the one of at most four index-returned Markdown documents that defines it),
//! exception clauses (a closed list of cue phrases), placeholders (a closed set of token shapes) and
//! capitalized normative keywords.
//!
//! Output is built only from validated tokens and citations; it names the kind, `path:line` and the
//! term, token or cue itself, then asks that these are kept. It never quotes clause text. The method
//! is narrow and refuses: a term with several definition sites, a truncated or failed search, a span
//! that is not one verified, bounded range, an over-bound line or item count, or any unreadable,
//! stale or over-bound file delivers nothing.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{has_term, sites};
use super::evidence::{Evidence, ReadLimits};
use super::proposals::find;
use super::render::{
    CitationStyle, FactText, Guarded, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::{Context, HookReason, HookReply, admit_after_read, generated};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{hook::Observation, secret_marker, settings::AssistSettings};
use airk_core::identity::framed_digest;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::Instant;

const MAX_SPAN_LINES: usize = 400;
const MAX_LINE_BYTES: usize = 4096;
const LINE_CAP: usize = 8;
const ITEM_CAP: usize = 48;
const MAX_ITEMS: usize = 12;
const MAX_TERMS: usize = 24;
const MAX_SEARCHES: usize = 4;
const MAX_DOCS: usize = 4;
const MAX_FILES: usize = 20;
const SEARCH_LIMIT: usize = 16;
const SCAN_MATCHES: usize = 100_000;
const SCAN_BYTES: usize = 64 * MAX_DOC_BYTES as usize;
const EXCEPTION_CUES: [&str; 16] = [
    "except",
    "unless",
    "does not apply",
    "do not apply",
    "other than",
    "with the exception of",
    "provided that",
    "regardless of",
    "irrespective of",
    "no matter",
    "even if",
    "even when",
    "only if",
    "only when",
    "only after",
    "whatever",
];
const HTML_TAGS: [&str; 14] = ["br", "p", "a", "b", "i", "em", "strong", "code", "pre", "ul", "ol", "li", "div", "span"];
const FLAGS: [&str; 6] = ["[TODO]", "[TBD]", "[FIXME]", "[XXX]", "TBD", "TBA"];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Placeholder {
    Braces(String),
    Shell(String),
    Angle(String),
    Flag(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Exception(&'static str),
    Placeholder(Placeholder),
    Normative(&'static str),
    Term { name: String, site: (String, u32) },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Item {
    line: u32,
    kind: Kind,
}

/// The pieces of a line, each with whether it lies inside an inline code span. A span opens with a
/// run of backticks and closes at the next run of exactly that length; an unmatched run is text.
fn pieces(line: &str) -> Vec<(&str, bool)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let (mut at, mut start) = (0, 0);
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let open = at;
        while at < bytes.len() && bytes[at] == b'`' {
            at += 1;
        }
        let run = at - open;
        let mut scan = at;
        let mut close = None;
        while scan < bytes.len() {
            if bytes[scan] != b'`' {
                scan += 1;
                continue;
            }
            let from = scan;
            while scan < bytes.len() && bytes[scan] == b'`' {
                scan += 1;
            }
            if scan - from == run {
                close = Some((from, scan));
                break;
            }
        }
        if let Some((from, after)) = close {
            out.push((&line[start..open], false));
            out.push((&line[open + run..from], true));
            start = after;
            at = after;
        }
    }
    out.push((&line[start..], false));
    out
}

fn outside(line: &str) -> String {
    pieces(line)
        .into_iter()
        .filter(|(_, inside)| !inside)
        .map(|(text, _)| text)
        .collect::<Vec<_>>()
        .join(" ")
}

fn inside(line: &str) -> Vec<&str> {
    pieces(line)
        .into_iter()
        .filter(|(_, inside)| *inside)
        .map(|(text, _)| text.trim())
        .collect()
}

/// Lines that are inert: fenced code blocks (by fence character and length) and HTML comments.
fn inert_lines(text: &str, budget: &ScanBudget<'_>) -> Option<Vec<bool>> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut comment = false;
    for item in budget.iter(text.lines()) {
        let line = item.ok()?;
        let trimmed = line.trim_start();
        let wide = line.starts_with('\t') || line.len() - trimmed.len() >= 4;
        if let Some((mark, length)) = fence {
            let run = trimmed.bytes().take_while(|b| *b == mark).count();
            out.push(true);
            if !wide && run >= length && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if comment {
            out.push(true);
            comment = !line.contains("-->");
            continue;
        }
        let ticks = trimmed.bytes().take_while(|b| *b == b'`').count();
        let tildes = trimmed.bytes().take_while(|b| *b == b'~').count();
        if !wide && ((ticks >= 3 && !trimmed[ticks..].contains('`')) || tildes >= 3) {
            fence = Some(if ticks >= 3 { (b'`', ticks) } else { (b'~', tildes) });
            out.push(true);
            continue;
        }
        if trimmed.starts_with("<!--") {
            out.push(true);
            comment = !trimmed.contains("-->");
            continue;
        }
        out.push(false);
    }
    Some(out)
}

fn token_chars(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && !secret_marker(name)
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn add(found: &mut Vec<Placeholder>, item: Placeholder) -> Option<()> {
    if !found.contains(&item) {
        if found.len() >= LINE_CAP {
            return None;
        }
        found.push(item);
    }
    Some(())
}

/// Names between `open` and `close`, such as `{{name}}`.
fn delimited(
    line: &str,
    open: &str,
    close: &str,
    make: fn(String) -> Placeholder,
    found: &mut Vec<Placeholder>,
) -> Option<()> {
    let mut rest = line;
    while let Some(start) = rest.find(open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(close) else { break };
        let name = after[..end].trim();
        if token_chars(name) {
            add(found, make(name.to_owned()))?;
        }
        rest = &after[end + close.len()..];
    }
    Some(())
}

/// Angle placeholders: `<NAME>` in capitals anywhere, and a lowercase `<name>` only inside code
/// and not as a generic argument or an HTML tag.
fn angled(segment: &str, code: bool, found: &mut Vec<Placeholder>) -> Option<()> {
    let bytes = segment.as_bytes();
    let mut at = 0;
    while let Some(open) = segment[at..].find('<') {
        let start = at + open;
        at = start + 1;
        let Some(len) = segment[start + 1..].find('>') else { break };
        let name = &segment[start + 1..start + 1 + len];
        let upper = (2..=32).contains(&name.len())
            && name.as_bytes()[0].is_ascii_uppercase()
            && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        let lower = code
            && (1..=24).contains(&name.len())
            && name.as_bytes()[0].is_ascii_lowercase()
            && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            && !HTML_TAGS.contains(&name)
            && (start == 0 || !bytes[start - 1].is_ascii_alphanumeric());
        if (upper || lower) && !secret_marker(name) {
            add(found, Placeholder::Angle(name.to_owned()))?;
        }
    }
    Some(())
}

/// The placeholders of one line. A line with more than `LINE_CAP` of them is refused.
fn placeholders(line: &str) -> Option<Vec<Placeholder>> {
    let mut found = Vec::new();
    let parts = pieces(line);
    let plain = parts
        .iter()
        .filter(|(_, inside)| !inside)
        .map(|(text, _)| *text)
        .collect::<Vec<_>>()
        .join(" ");
    delimited(&plain, "{{", "}}", Placeholder::Braces, &mut found)?;
    delimited(&plain, "${", "}", Placeholder::Shell, &mut found)?;
    for (text, in_code) in &parts {
        if *in_code {
            delimited(text, "{{", "}}", Placeholder::Braces, &mut found)?;
            delimited(text, "${", "}", Placeholder::Shell, &mut found)?;
        }
        angled(text, *in_code, &mut found)?;
    }
    for flag in FLAGS {
        let mut from = 0;
        while let Some(at) = plain[from..].find(flag) {
            let (start, end) = (from + at, from + at + flag.len());
            let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            let edge = flag.starts_with('[')
                || ((start == 0 || !word(plain.as_bytes()[start - 1]))
                    && (end == plain.len() || !word(plain.as_bytes()[end])));
            if edge {
                add(&mut found, Placeholder::Flag(flag))?;
            }
            from = end;
        }
    }
    Some(found)
}

/// Capitalized requirement keywords outside code, with `NOT` attached when it follows.
fn normative(line: &str) -> Vec<&'static str> {
    let plain = outside(line);
    let words: Vec<&str> = plain
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .collect();
    let mut found: Vec<&'static str> = Vec::new();
    for (n, word) in words.iter().enumerate() {
        let negated = words.get(n + 1) == Some(&"NOT");
        let token = match (*word, negated) {
            ("MUST", false) => "MUST",
            ("MUST", true) => "MUST NOT",
            ("SHALL", false) => "SHALL",
            ("SHALL", true) => "SHALL NOT",
            ("SHOULD", false) => "SHOULD",
            ("SHOULD", true) => "SHOULD NOT",
            ("MAY", _) => "MAY",
            _ => continue,
        };
        if !found.contains(&token) {
            found.push(token);
        }
    }
    found
}

fn cue(line: &str) -> Option<&'static str> {
    let plain = outside(line);
    EXCEPTION_CUES.iter().copied().find(|cue| has_term(&plain, cue))
}

/// A backticked name that can be a defined term and cannot carry a credential.
fn term_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    (3..=40).contains(&token.len())
        && token.as_bytes()[0].is_ascii_alphabetic()
        && token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && !token.ends_with(['.', '-'])
        && token.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !(token.len() >= 16 && token.bytes().all(|b| b.is_ascii_hexdigit()))
        && !secret_marker(token)
        && !matches!(lower.as_str(), "true" | "false" | "null" | "none")
}

fn separator(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('|') && line.contains('-') && line.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '))
}

/// Table rows that list `term` (lowercase) as a value cell with a description after it. The
/// header row of a table and the first cell, which the shared reader covers, are not counted.
fn value_sites(text: &str, inert: &[bool], term: &str) -> Vec<u32> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for (index, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if inert.get(index).copied().unwrap_or(true)
            || !line.starts_with('|')
            || lines.get(index + 1).is_some_and(|next| separator(next))
        {
            continue;
        }
        let inner = line.replace("\\|", "\u{1}");
        let cells: Vec<&str> = inner.trim_matches('|').split('|').collect();
        let hit = cells.iter().enumerate().skip(1).any(|(at, cell)| {
            at + 1 < cells.len()
                && cell.trim().trim_matches('`').eq_ignore_ascii_case(term)
                && !cells[at + 1..].iter().all(|rest| rest.trim().is_empty())
        });
        if hit {
            found.push(index as u32 + 1);
        }
    }
    found
}

struct Doc {
    text: String,
    inert: Vec<bool>,
}

impl Doc {
    fn new(text: String, budget: &ScanBudget<'_>) -> Option<Self> {
        budget.charge_bytes(text.len()).ok()?;
        let inert = inert_lines(&text, budget)?;
        Some(Self { text, inert })
    }
}

/// Every definition-site line of a term in one document. More than one is a conflict.
fn doc_sites(doc: &Doc, term: &str, budget: &ScanBudget<'_>) -> Option<Vec<u32>> {
    budget.charge_bytes(doc.text.len()).ok()?;
    let lower = term.to_ascii_lowercase();
    let mut lines = sites(&doc.text, &lower);
    lines.extend(value_sites(&doc.text, &doc.inert, &lower));
    lines.sort_unstable();
    lines.dedup();
    Some(lines)
}

struct Scanned {
    items: Vec<Item>,
    /// Backticked terms of the span with the line each first appears on.
    terms: Vec<(String, u32)>,
}

fn push(items: &mut Vec<Item>, budget: &ScanBudget<'_>, line: u32, kind: Kind) -> Option<()> {
    budget.charge_matches(1).ok()?;
    if items.len() >= ITEM_CAP {
        return None;
    }
    items.push(Item { line, kind });
    Some(())
}

fn scan(doc: &Doc, numbers: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<Scanned> {
    let lines: Vec<&str> = doc.text.lines().collect();
    let live = |number: u32| -> Option<&str> {
        let index = (number as usize).checked_sub(1)?;
        (!doc.inert.get(index).copied()?).then(|| lines.get(index).copied()).flatten()
    };
    let mut items = Vec::new();
    let mut terms: Vec<(String, u32)> = Vec::new();
    for number in budget.iter(numbers.iter().copied()) {
        let number = number.ok()?;
        let Some(line) = live(number) else { continue };
        if line.len() > MAX_LINE_BYTES {
            return None;
        }
        let next = live(number + 1).filter(|_| numbers.contains(&(number + 1)));
        let joined = next.map_or_else(|| line.to_owned(), |next| format!("{line} {next}"));
        let across = cue(&joined).filter(|_| next.and_then(cue).is_none());
        if let Some(found) = cue(line).or(across) {
            push(&mut items, budget, number, Kind::Exception(found))?;
        }
        for token in placeholders(line)? {
            push(&mut items, budget, number, Kind::Placeholder(token))?;
        }
        for word in normative(line) {
            push(&mut items, budget, number, Kind::Normative(word))?;
        }
        for token in inside(line) {
            if term_token(token) && !terms.iter().any(|(known, _)| known == token) && terms.len() < MAX_TERMS {
                terms.push((token.to_owned(), number));
            }
        }
    }
    Some(Scanned { items, terms })
}

#[derive(Clone)]
struct Shared {
    root: PathBuf,
    doc: String,
    style: CitationStyle,
    prefix: bool,
    limit: usize,
    returned: Vec<Observation>,
}

struct Resolved {
    /// Terms without a definition site in the document, still to search for, at most `MAX_SEARCHES`.
    needs: Vec<String>,
    fact: Option<VerifiedFact>,
}

/// Reads and scans a candidate document once. An absent file is skipped; an unreadable one refuses.
fn ensure(
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    docs: &mut BTreeMap<String, Option<Doc>>,
    path: &str,
) -> Option<()> {
    if docs.contains_key(path) {
        return Some(());
    }
    let doc = if safe_path(path) && is_prose(path) {
        match files.load(path).ok()? {
            Some(text) => Some(Doc::new(text, budget)?),
            None => None,
        }
    } else {
        None
    };
    docs.insert(path.to_owned(), doc);
    Some(())
}

fn cite(path: &str, first: u32, through: Option<u32>, style: CitationStyle) -> Option<Guarded<String>> {
    render_citation(
        path,
        Some(LineAnchor { first: u64::from(first), through: through.map(u64::from), outside: false }),
        style,
    )
}

fn write_placeholder(out: &mut FactText, token: &Placeholder) -> Option<()> {
    let name = |out: &mut FactText, name: &str| out.push(&render_token(TokenKind::Value, name)?);
    match token {
        Placeholder::Braces(text) => {
            out.literal("{{")?;
            name(out, text)?;
            out.literal("}}")
        }
        Placeholder::Shell(text) => {
            out.literal("${")?;
            name(out, text)?;
            out.literal("}")
        }
        Placeholder::Angle(text) => {
            out.literal("<")?;
            name(out, text)?;
            out.literal(">")
        }
        Placeholder::Flag(flag) => out.literal(flag),
    }
}

fn write_item(out: &mut FactText, shared: &Shared, item: &Item) -> Option<()> {
    let at = cite(&shared.doc, item.line, None, shared.style)?;
    out.literal("\n- ")?;
    match &item.kind {
        Kind::Exception(cue) => {
            out.literal("exception clause (cue `")?;
            out.literal(cue)?;
            out.literal("`) at ")?;
        }
        Kind::Placeholder(token) => {
            out.literal("placeholder `")?;
            write_placeholder(out, token)?;
            out.literal("` at ")?;
        }
        Kind::Normative(word) => {
            out.literal("normative keyword `")?;
            out.literal(word)?;
            out.literal("` at ")?;
        }
        Kind::Term { name, site } => {
            let defined = cite(&site.0, site.1, None, shared.style)?;
            out.literal("defined term `")?;
            out.push(&render_token(TokenKind::Value, name)?)?;
            out.literal("` at ")?;
            out.push(&at)?;
            out.literal("; defined at ")?;
            return out.push(&defined);
        }
    }
    out.push(&at)
}

/// Resolves the span against the working folder. Every read goes through one evidence set that is
/// verified again before the fact is returned.
fn resolve(shared: &Shared, found: &[(String, Vec<String>)], budget: &ScanBudget<'_>) -> Option<Resolved> {
    let mut files = Evidence::open(
        &shared.root,
        budget.token(),
        ReadLimits { files: MAX_FILES, file_bytes: MAX_DOC_BYTES, total_bytes: 24 * MAX_DOC_BYTES },
    )
    .ok()?;
    let doc = Doc::new(files.load(&shared.doc).ok()??, budget)?;
    let spanned: Vec<Observation> = shared.returned.iter().filter(|o| o.path == shared.doc).cloned().collect();
    let numbers = generated::observed_lines(&doc.text, &spanned)?;
    let (first, last) = (*numbers.first()?, *numbers.last()?);
    if numbers.len() > MAX_SPAN_LINES || (last - first) as usize + 1 != numbers.len() {
        return None;
    }
    let Scanned { mut items, terms } = scan(&doc, &numbers, budget)?;
    let mut docs: BTreeMap<String, Option<Doc>> = BTreeMap::new();
    let mut needs: Vec<String> = Vec::new();
    for (term, line) in &terms {
        let own = doc_sites(&doc, term, budget)?;
        let site = match own.as_slice() {
            [one] => Some((shared.doc.clone(), *one)),
            [] => {
                if needs.len() >= MAX_SEARCHES {
                    continue;
                }
                needs.push(term.clone());
                let paths = found.iter().find(|(known, _)| known == term).map(|(_, paths)| paths.as_slice());
                let mut all: Vec<(String, u32)> = Vec::new();
                for path in paths.unwrap_or_default().iter().take(MAX_DOCS) {
                    ensure(&mut files, budget, &mut docs, path)?;
                    if let Some(Some(other)) = docs.get(path.as_str()) {
                        for site in doc_sites(other, term, budget)? {
                            all.push((path.clone(), site));
                        }
                    }
                }
                match all.as_slice() {
                    [one] => Some(one.clone()),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(site) = site {
            push(&mut items, budget, *line, Kind::Term { name: term.clone(), site })?;
        }
    }
    items.sort();
    items.dedup();
    let kept: Vec<&Item> = items
        .iter()
        .filter(|item| write_item(&mut FactText::new(shared.limit), shared, item).is_some())
        .collect();
    if kept.is_empty() {
        return Some(Resolved { needs, fact: None });
    }
    let range = cite(&shared.doc, first, (last > first).then_some(last), shared.style)?;
    let mut out = FactText::new(shared.limit);
    out.literal("Meaning inside the span ")?;
    out.push(&range)?;
    if shared.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal(":")?;
    for item in kept.iter().take(MAX_ITEMS) {
        write_item(&mut out, shared, item)?;
    }
    let more = kept.len().saturating_sub(MAX_ITEMS);
    if more > 0 {
        out.literal("\n")?;
        out.push(&render_token(TokenKind::Value, &more.to_string())?)?;
        out.literal(" further items not listed (limit 12).")?;
    }
    out.literal("\nKeep these when rewriting the span.")?;
    let fact = out.finish(files.verify_cited(&shared.root)?)?;
    Some(Resolved { needs, fact: Some(fact) })
}

/// The other Markdown documents a text search returned. A full page or more than `MAX_DOCS`
/// documents may hide a competing definition, so the term is left unresolved.
fn markdown_hits(reply: &Value, doc: &str) -> Option<Vec<String>> {
    let results = reply.get("results")?.as_array()?;
    if results.len() >= SEARCH_LIMIT {
        return None;
    }
    let mut found: Vec<String> = Vec::new();
    for item in results {
        let path = item.get("path")?.as_str()?;
        if path != doc && is_prose(path) && safe_path(path) && !found.iter().any(|known| known == path) {
            found.push(path.to_owned());
        }
    }
    (found.len() <= MAX_DOCS).then_some(found)
}

/// Whether this event may start a prose check: the switch and a ranged read of the named file.
fn admitted(settings: &AssistSettings, doc: &str, returned: &[Observation]) -> bool {
    settings.fact_prose_invariants
        && returned.iter().any(|o| {
            o.path == doc
                && is_prose(&o.path)
                && safe_path(&o.path)
                && o.first_line.is_some()
                && o.last_line.is_some()
                && !o.line_sha256.is_empty()
        })
}

async fn pass(job: &mut Resolution, shared: &Shared, found: Vec<(String, Vec<String>)>) -> Option<Resolved> {
    let shared = shared.clone();
    job.blocking(ScanLimits { matches: SCAN_MATCHES, bytes: SCAN_BYTES }, move |budget| {
        resolve(&shared, &found, budget)
    })
    .await
    .ok()
    .flatten()
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (doc, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::ProseEdit, root)?;
        let TaskPayload::ProseEdit(doc) = slot.payload else { return None };
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, doc, returned) {
            return None;
        }
        (doc.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, Duration::from_millis(100)) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let shared = Shared {
        root: Path::new(root).to_owned(),
        doc,
        style: if cx.wording.wiki { CitationStyle::Wiki } else { CitationStyle::Code },
        prefix: cx.wording.prefix,
        limit: cx.wording.max_bytes,
        returned: returned.to_vec(),
    };
    let Some(first) = pass(&mut job, &shared, Vec::new()).await else { return nothing() };
    let prepared = if first.needs.is_empty() {
        first.fact
    } else {
        // A search that fails or runs out of time is not the same as one that finds nothing.
        let mut found = Vec::new();
        for term in &first.needs {
            let Ok(Some(Some(reply))) = job.search(Box::pin(find(cx, index, term, "text", SEARCH_LIMIT, cutoff))).await
            else {
                return nothing();
            };
            if let Some(paths) = markdown_hits(&reply, &shared.doc) {
                found.push((term.clone(), paths));
            }
        }
        pass(&mut job, &shared, found).await.and_then(|second| second.fact)
    };
    let Some(prepared) = prepared else { return nothing() };
    let digest = framed_digest(
        b"prose-invariants/2",
        &[index.as_bytes(), prepared.root().as_os_str().as_encoded_bytes(), prepared.text().as_bytes()],
    );
    let fact = format!("prose:{digest}");
    let reply = admit_after_read(cx, &fact, prepared, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::ProseEdit, root).is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late { HookReply::nothing(HookReason::NothingToAdd) } else { reply }))
}

#[cfg(test)]
mod tests;

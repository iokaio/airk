// SPDX-License-Identifier: Apache-2.0
//! N17, decision A31: what a rewrite of a prose span must not lose.
//!
//! After an explicit `edit_prose` request that names exactly one Markdown file, and a completed
//! read of a contiguous, verified range of that file, the lines the read returned are the span about
//! to be edited. The shared Markdown reader separates live prose from inert markup and code.
//! Four kinds of item are found mechanically: defined terms (a backticked name with exactly one definition site
//! of the shared N19 reader, or a table row that lists it as a value, in the same document or, when
//! it has none there, in the one of at most four index-returned Markdown documents that defines it),
//! exception clauses, placeholders and capitalized normative keywords. Only term names and
//! placeholder operands are read from same-line inline code.
//!
//! Output is built only from validated tokens and citations; it names the kind, `path:line` and the
//! term, token or cue itself, then asks that these are kept. It never quotes clause text. The method
//! is narrow: an incomplete search or competing sites supply no definition. An unverified range,
//! an unavailable candidate file or a scan past the configured bounds delivers nothing.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{block_text, has_term, heading, is_site};
use super::evidence::{Evidence, ReadLimits};
use super::proposals::find;
use super::render::{
    CitationStyle, FactText, Guarded, LineAnchor, TokenKind, VerifiedFact, render_citation,
    render_token,
};
use super::search::{SearchCompleteness, classify, decode_reply};
use super::text::{OperandKind, TextFormat, span_range, structural_spans};
use super::{Context, HookReason, HookReply, admit_after_read, generated};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::tools::FindKind;
use airk_core::agent_assist::{hook::Observation, secret_marker, settings::AssistSettings};
use airk_core::identity::framed_digest;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::Instant;

const MAX_SPAN_LINES: usize = 400;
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
const HTML_TAGS: [&str; 14] = [
    "br", "p", "a", "b", "i", "em", "strong", "code", "pre", "ul", "ol", "li", "div", "span",
];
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

fn token_chars(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && !secret_marker(name)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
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
    budget: &ScanBudget<'_>,
) -> Option<()> {
    let mut rest = line;
    while let Some(start) = rest.find(open) {
        budget.charge_matches(1).ok()?;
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
fn angled(
    segment: &str,
    code: bool,
    found: &mut Vec<Placeholder>,
    budget: &ScanBudget<'_>,
) -> Option<()> {
    let bytes = segment.as_bytes();
    let mut at = 0;
    while let Some(open) = segment[at..].find('<') {
        budget.charge_matches(1).ok()?;
        let start = at + open;
        at = start + 1;
        let Some(len) = segment[start + 1..].find('>') else {
            break;
        };
        let name = &segment[start + 1..start + 1 + len];
        let upper = (2..=32).contains(&name.len())
            && name.as_bytes()[0].is_ascii_uppercase()
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        let lower = code
            && (1..=24).contains(&name.len())
            && name.as_bytes()[0].is_ascii_lowercase()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            && !HTML_TAGS.contains(&name)
            && (start == 0 || !bytes[start - 1].is_ascii_alphanumeric());
        if (upper || lower) && !secret_marker(name) {
            add(found, Placeholder::Angle(name.to_owned()))?;
        }
    }
    Some(())
}

/// The placeholders of one visible prose or code segment. A single cap covers the physical line.
fn placeholders(
    segment: &str,
    code: bool,
    found: &mut Vec<Placeholder>,
    budget: &ScanBudget<'_>,
) -> Option<()> {
    delimited(segment, "{{", "}}", Placeholder::Braces, found, budget)?;
    delimited(segment, "${", "}", Placeholder::Shell, found, budget)?;
    angled(segment, code, found, budget)?;
    if code {
        return Some(());
    }
    for item in budget.iter(FLAGS) {
        let flag = item.ok()?;
        let mut from = 0;
        while let Some(at) = segment[from..].find(flag) {
            budget.charge_matches(1).ok()?;
            let (start, end) = (from + at, from + at + flag.len());
            let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            let edge = flag.starts_with('[')
                || ((start == 0 || !word(segment.as_bytes()[start - 1]))
                    && (end == segment.len() || !word(segment.as_bytes()[end])));
            if edge {
                add(found, Placeholder::Flag(flag))?;
            }
            from = end;
        }
    }
    Some(())
}

/// Attach NOT only when both words are live and separated by whitespace or emphasis.
fn normative(plain: &str, budget: &ScanBudget<'_>) -> Option<Vec<&'static str>> {
    let mut words = plain
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|word| !word.is_empty())
        .peekable();
    let mut found = Vec::new();
    while let Some(word) = words.next() {
        budget.charge_matches(1).ok()?;
        let Some(&next) = words.peek() else { break };
        let start = word.as_ptr().addr() - plain.as_ptr().addr() + word.len();
        let end = next.as_ptr().addr() - plain.as_ptr().addr();
        if !plain[start..end]
            .bytes()
            .all(|b| b.is_ascii_whitespace() || matches!(b, b'*' | b'_'))
        {
            continue;
        }
        let negated = next.eq_ignore_ascii_case("NOT");
        let token = match (word, negated) {
            ("MUST", false) => "MUST",
            ("MUST", true) => "MUST NOT",
            ("SHALL", false) => "SHALL",
            ("SHALL", true) => "SHALL NOT",
            ("SHOULD", false) => "SHOULD",
            ("SHOULD", true) => "SHOULD NOT",
            ("MAY", false) => "MAY",
            _ => continue,
        };
        if !found.contains(&token) {
            found.push(token);
        }
    }
    Some(found)
}

fn cue(plain: &str, budget: &ScanBudget<'_>) -> Option<Option<&'static str>> {
    for item in budget.iter(EXCEPTION_CUES) {
        let candidate = item.ok()?;
        if has_term(plain, candidate) {
            return Some(Some(candidate));
        }
    }
    Some(None)
}

/// A backticked name that can be a defined term and cannot carry a credential.
fn term_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    (3..=40).contains(&token.len())
        && token.as_bytes()[0].is_ascii_alphabetic()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && !token.ends_with(['.', '-'])
        && token.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !(token.len() >= 16 && token.bytes().all(|b| b.is_ascii_hexdigit()))
        && !secret_marker(token)
        && !matches!(lower.as_str(), "true" | "false" | "null" | "none")
}

fn separator(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('|')
        && line.contains('-')
        && line.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '))
}

#[derive(Default)]
struct DocLine {
    prose: Vec<Range<usize>>,
    code: Vec<Inline>,
    complete: Option<String>,
}

struct Doc {
    text: String,
    lines: Vec<DocLine>,
}

struct Inline {
    envelope: Range<usize>,
    body: Range<usize>,
}

/// Inspect only the adjacent delimiter bytes of an already typed operand.
fn inline_span(source: &str, body: Range<usize>, budget: &ScanBudget<'_>) -> Option<Inline> {
    let bytes = source.as_bytes();
    let mut width = 0;
    for item in budget.iter(bytes.get(..body.start)?.iter().rev()) {
        if *item.ok()? != b'`' {
            break;
        }
        width += 1;
    }
    let end = body.end.checked_add(width)?;
    if width == 0 {
        return None;
    }
    for item in budget.iter(bytes.get(body.end..end)?) {
        if *item.ok()? != b'`' {
            return None;
        }
    }
    Some(Inline {
        envelope: body.start - width..end,
        body,
    })
}

/// Recognize a definition only on a structurally complete line. An inline term
/// can be an operand, but a tag, comment or arbitrary sample cannot fill a gap.
fn complete_line(
    text: &str,
    layout: Range<usize>,
    line: &DocLine,
    budget: &ScanBudget<'_>,
) -> Option<Option<String>> {
    if line.prose.is_empty() {
        return Some(None);
    }
    let mut prose = line.prose.iter().peekable();
    let mut code = line.code.iter().peekable();
    let mut at = layout.start;
    let mut complete = String::with_capacity(layout.len());
    while at < layout.end {
        budget.charge_matches(1).ok()?;
        let inline = match (prose.peek(), code.peek()) {
            (None, None) => return Some(None),
            (Some(left), Some(right)) => right.envelope.start < left.start,
            (None, Some(_)) => true,
            (Some(_), None) => false,
        };
        let part = if inline {
            let code = code.next()?;
            let body = text.get(code.body.clone())?.trim();
            if !token_chars(body) {
                return Some(None);
            }
            complete.push('`');
            complete.push_str(body);
            complete.push('`');
            &code.envelope
        } else {
            let prose = prose.next()?;
            complete.push_str(text.get(prose.clone())?);
            prose
        };
        if part.start != at {
            return Some(None);
        }
        at = part.end;
    }
    Some((at == layout.end).then_some(complete))
}

impl Doc {
    fn new(text: String, budget: &ScanBudget<'_>) -> Option<Self> {
        let mut lines = Vec::new();
        for item in budget.iter(text.lines()) {
            item.ok()?;
            lines.push(DocLine::default());
        }
        let parts = structural_spans(text.as_bytes(), TextFormat::Markdown, budget).ok()?;
        for item in budget.iter(parts.live) {
            let span = item.ok()?;
            let line = lines.get_mut(span.line.checked_sub(1)?)?;
            line.prose.push(span_range(&text, span.text)?);
        }
        for item in budget.iter(parts.operands) {
            let span = item.ok()?;
            if span.kind != OperandKind::InlineCode {
                continue;
            }
            budget.charge_bytes(span.text.len()).ok()?;
            if !span.text.contains('\n') {
                let body = span_range(&text, span.text)?;
                let line = lines.get_mut(span.line.checked_sub(1)?)?;
                line.code.push(inline_span(&text, body, budget)?);
            }
        }
        for item in budget.iter(text.lines().zip(&mut lines)) {
            let (raw, line) = item.ok()?;
            let at = raw.as_ptr().addr() - text.as_ptr().addr();
            line.complete = complete_line(&text, at..at + raw.len(), line, budget)?;
        }
        Some(Self { text, lines })
    }

    fn complete(&self, index: usize) -> Option<&str> {
        self.lines.get(index)?.complete.as_deref()
    }
}

/// A complete header or definition line is required, and two sites refute uniqueness.
fn doc_sites(doc: &Doc, term: &str, budget: &ScanBudget<'_>) -> Option<Vec<u32>> {
    let term = term.to_ascii_lowercase();
    let mut found = Vec::new();
    for item in budget.iter(0..doc.lines.len()) {
        let index = item.ok()?;
        let Some(raw) = doc.complete(index) else {
            continue;
        };
        let line = raw.trim();
        let header = doc.complete(index + 1).is_some_and(separator);
        let mut table_value = false;
        if line.starts_with('|') && !header {
            let inner = line.replace("\\|", "\u{1}");
            let mut seen_value = false;
            for item in budget.iter(inner.trim_matches('|').split('|').skip(1)) {
                let cell = item.ok()?.trim();
                if seen_value && !cell.is_empty() {
                    table_value = true;
                    break;
                }
                seen_value |= cell.trim_matches('`').eq_ignore_ascii_case(&term);
            }
        }
        if (!header && heading(line).is_none() && is_site(block_text(line), &term)) || table_value {
            found.push(u32::try_from(index + 1).ok()?);
            if found.len() == 2 {
                break;
            }
        }
    }
    Some(found)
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
    let mut items = Vec::new();
    let mut terms: Vec<(String, u32)> = Vec::new();
    let mut seen_terms = BTreeSet::new();
    for number in budget.iter(numbers.iter().copied()) {
        let number = number.ok()?;
        let index = usize::try_from(number.checked_sub(1)?).ok()?;
        let line = doc.lines.get(index)?;
        let mut line_cue = None;
        let mut found = Vec::new();
        let mut statement = line
            .complete
            .as_ref()
            .map(|line| String::with_capacity(line.len()));
        for item in budget.iter(&line.prose) {
            let prose = &doc.text[item.ok()?.clone()];
            placeholders(prose, false, &mut found, budget)?;
            if let Some(statement) = &mut statement {
                // Complete coverage proves the only intervening bytes are typed inline
                // operands. Keep an operand in that position without interpreting it.
                if !statement.is_empty() {
                    statement.push_str(" inline-code-operand ");
                }
                statement.push_str(prose);
            }
        }
        if let Some(statement) = &statement {
            line_cue = cue(statement, budget)?;
            // Inline operands are opaque, including anything that could negate a modal.
            if line.code.is_empty() {
                for word in normative(statement, budget)? {
                    push(&mut items, budget, number, Kind::Normative(word))?;
                }
            }
        }
        if line_cue.is_none()
            && numbers.contains(&number.checked_add(1)?)
            && line.code.is_empty()
            && doc
                .lines
                .get(index + 1)
                .is_some_and(|next| next.code.is_empty())
            && let Some(current) = doc.complete(index)
            && !current.trim_end().ends_with(['.', '!', '?', ':', ';'])
            && let Some(next) = doc.complete(index + 1)
            && cue(next, budget)?.is_none()
        {
            line_cue = cue(&format!("{current} {next}"), budget)?;
        }
        if let Some(cue) = line_cue {
            push(&mut items, budget, number, Kind::Exception(cue))?;
        }
        for item in budget.iter(&line.code) {
            let token = doc.text.get(item.ok()?.body.clone())?.trim();
            placeholders(token, true, &mut found, budget)?;
            if term_token(token) && !seen_terms.contains(token) {
                if terms.len() == MAX_TERMS {
                    return None;
                }
                seen_terms.insert(token);
                terms.push((token.to_owned(), number));
            }
        }
        for token in found {
            push(&mut items, budget, number, Kind::Placeholder(token))?;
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

/// Load candidate evidence once. An unavailable result could hide a competing definition.
fn ensure(
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    docs: &mut BTreeMap<String, Doc>,
    path: &str,
) -> Option<()> {
    if !docs.contains_key(path) {
        if !safe_path(path) || !is_prose(path) {
            return None;
        }
        let text = files.load(path).ok()??;
        docs.insert(path.to_owned(), Doc::new(text, budget)?);
    }
    Some(())
}

fn cite(
    path: &str,
    first: u32,
    through: Option<u32>,
    style: CitationStyle,
) -> Option<Guarded<String>> {
    render_citation(
        path,
        Some(LineAnchor {
            first: u64::from(first),
            through: through.map(u64::from),
            outside: false,
        }),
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
fn resolve(
    shared: &Shared,
    found: &[(String, Vec<String>)],
    budget: &ScanBudget<'_>,
) -> Option<Resolved> {
    let mut files = Evidence::open(
        &shared.root,
        budget.token(),
        ReadLimits {
            files: MAX_FILES,
            file_bytes: MAX_DOC_BYTES,
            total_bytes: 24 * MAX_DOC_BYTES,
        },
    )
    .ok()?;
    let doc = Doc::new(files.load(&shared.doc).ok()??, budget)?;
    let mut spanned = Vec::new();
    for item in budget.iter(&shared.returned) {
        let item = item.ok()?;
        if item.path == shared.doc {
            spanned.push(item.clone());
        }
    }
    let numbers = generated::observed_lines(&doc.text, &spanned)?;
    let (first, last) = (*numbers.first()?, *numbers.last()?);
    if numbers.len() > MAX_SPAN_LINES || (last - first) as usize + 1 != numbers.len() {
        return None;
    }
    let Scanned { mut items, terms } = scan(&doc, &numbers, budget)?;
    let mut docs: BTreeMap<String, Doc> = BTreeMap::new();
    let mut needs: Vec<String> = Vec::new();
    for item in budget.iter(&terms) {
        let (term, line) = item.ok()?;
        let own = doc_sites(&doc, term, budget)?;
        let site = match own.as_slice() {
            [one] => Some((shared.doc.clone(), *one)),
            [] => {
                if needs.len() >= MAX_SEARCHES {
                    continue;
                }
                needs.push(term.clone());
                let mut paths = None;
                for item in budget.iter(found) {
                    let (known, candidates) = item.ok()?;
                    if known == term {
                        paths = Some(candidates.as_slice());
                        break;
                    }
                }
                let mut all: Vec<(String, u32)> = Vec::new();
                for item in budget.iter(paths.unwrap_or_default()) {
                    let path = item.ok()?;
                    ensure(&mut files, budget, &mut docs, path)?;
                    if let Some(other) = docs.get(path.as_str()) {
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
            push(
                &mut items,
                budget,
                *line,
                Kind::Term {
                    name: term.clone(),
                    site,
                },
            )?;
        }
    }
    items.sort();
    items.dedup();
    let mut kept = Vec::with_capacity(items.len());
    for item in budget.iter(&items) {
        let item = item.ok()?;
        if write_item(&mut FactText::new(shared.limit), shared, item).is_some() {
            kept.push(item);
        }
    }
    if kept.is_empty() {
        return Some(Resolved { needs, fact: None });
    }
    let range = cite(
        &shared.doc,
        first,
        (last > first).then_some(last),
        shared.style,
    )?;
    let mut out = FactText::new(shared.limit);
    out.literal("Meaning inside the span ")?;
    out.push(&range)?;
    if shared.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal(":")?;
    for item in budget.iter(kept.iter().take(MAX_ITEMS)) {
        write_item(&mut out, shared, item.ok()?)?;
    }
    let more = kept.len().saturating_sub(MAX_ITEMS);
    if more > 0 {
        out.literal("\n")?;
        out.push(&render_token(TokenKind::Value, &more.to_string())?)?;
        out.literal(" further items not listed (limit 12).")?;
    }
    out.literal("\nKeep these when rewriting the span.")?;
    let fact = out.finish(files.verify_cited(&shared.root)?)?;
    Some(Resolved {
        needs,
        fact: Some(fact),
    })
}

/// The other Markdown documents a text search returned. A full page or more than `MAX_DOCS`
/// documents may hide a competing definition, so the term is left unresolved.
fn markdown_hits(
    reply: Value,
    term: &str,
    doc: &str,
    budget: &ScanBudget<'_>,
) -> Option<Vec<String>> {
    let reply = decode_reply(reply)?;
    let SearchCompleteness::Complete(complete) = classify(&reply, SEARCH_LIMIT) else {
        return None;
    };
    let reply = complete.reply();
    if reply.query != term || reply.kind != Some(FindKind::Text) || !reply.changed.is_empty() {
        return None;
    }
    let mut found = Vec::new();
    for item in budget.iter(&reply.results) {
        let hit = item.ok()?;
        if hit.kind != FindKind::Text {
            return None;
        }
        let path = &hit.path;
        if path != doc && is_prose(path) {
            if !safe_path(path) {
                return None;
            }
            if !found.contains(path) {
                if found.len() == MAX_DOCS {
                    return None;
                }
                found.push(path.clone());
            }
        }
    }
    Some(found)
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

async fn pass(
    job: &mut Resolution,
    shared: &Shared,
    replies: Vec<(String, Value)>,
    limits: ScanLimits,
) -> Option<(Resolved, ScanLimits)> {
    let shared = shared.clone();
    job.blocking(limits, move |budget| {
        let mut found = Vec::new();
        for item in budget.iter(replies) {
            let (term, reply) = item.ok()?;
            if let Some(paths) = markdown_hits(reply, &term, &shared.doc, budget) {
                found.push((term, paths));
            }
            budget.checkpoint().ok()?;
        }
        let resolved = resolve(&shared, &found, budget)?;
        Some((resolved, budget.remaining()))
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
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::ProseEdit, root)?;
        let TaskPayload::ProseEdit(doc) = slot.payload else {
            return None;
        };
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, doc, returned)
        {
            return None;
        }
        (doc.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        Duration::from_millis(100),
    ) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let shared = Shared {
        root: Path::new(root).to_owned(),
        doc,
        style: if cx.wording.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        },
        prefix: cx.wording.prefix,
        limit: cx.wording.max_bytes,
        returned: returned.to_vec(),
    };
    let limits = ScanLimits {
        matches: SCAN_MATCHES,
        bytes: SCAN_BYTES,
    };
    let Some((first, remaining)) = pass(&mut job, &shared, Vec::new(), limits).await else {
        return nothing();
    };
    let prepared = if first.needs.is_empty() {
        first.fact
    } else {
        // A search that fails or runs out of time is not the same as one that finds nothing.
        let mut found = Vec::new();
        for term in &first.needs {
            let Ok(Some(Some(reply))) = job
                .search(Box::pin(find(
                    cx,
                    index,
                    term,
                    "text",
                    SEARCH_LIMIT,
                    cutoff,
                )))
                .await
            else {
                return nothing();
            };
            found.push((term.clone(), reply));
        }
        pass(&mut job, &shared, found, remaining)
            .await
            .and_then(|(second, _)| second.fact)
    };
    let Some(prepared) = prepared else {
        return nothing();
    };
    let digest = framed_digest(
        b"prose-invariants/2",
        &[
            index.as_bytes(),
            prepared.root().as_os_str().as_encoded_bytes(),
            prepared.text().as_bytes(),
        ],
    );
    let fact = format!("prose:{digest}");
    let reply = admit_after_read(cx, &fact, prepared, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ProseEdit, root)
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

// SPDX-License-Identifier: Apache-2.0
//! N6, decision A28: which decisions a design proposal rests on, and what each one's status is.
//!
//! After an explicit `review_proposal` request and a completed read of a Markdown document, the
//! decisions the observed lines of the document name are resolved: at most six ADR or decision
//! identifiers ("ADR 0028", "Decision A14") or relative links to decision files. Each identifier is
//! found through the index's own text search, then read from the working folder. A decision is the
//! heading, or the leading identifier of a line, that names it. Its status is the marker of the
//! shared N19 reader in the decision's own body, never one inherited from a nested decision, and an
//! "Open questions" section is labelled open. An explicit exception line is listed when it carries no
//! negation, and the backticked unqualified code name of an invariant line in an accepted decision is
//! looked up as a definition (at most four lookups) to name the implementation that relies on it.
//!
//! Output is built only from validated tokens and citations; it holds identifiers, paths, lines and
//! closed status words, never decision prose. A superseded decision is labelled as unable to block.
//! The method is narrow and refuses: when a decision is defined twice with status markers, a
//! fragment link matches no single heading, a definition is not unique or cannot be verified, a
//! search fails, or any file is unreadable, stale or over a bound, the affected item is omitted or
//! nothing is delivered.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{Status, block_text, has_term, heading, nearest, statuses, word_byte};
use super::evidence::{Evidence, ReadLimits};
use super::render::{
    CitationStyle, FactText, Guarded, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::{Context, HookReason, HookReply, admit_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::session::TaskKind;
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings, tools::FIND_SCHEMA};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::Instant;

const MAX_DECISIONS: usize = 6;
const MAX_LOOKUPS: usize = 4;
const MAX_CANDIDATES: usize = 4;
const MAX_EXCEPTIONS: usize = 2;
const MAX_INVARIANTS: usize = 2;
const MAX_FILES: usize = 40;
const SEARCH_LIMIT: usize = 16;
const DEFINITION_LIMIT: usize = 4;
const SCAN_MATCHES: usize = 400_000;
const SCAN_BYTES: usize = 8 * MAX_DOC_BYTES as usize;
const INVARIANT_WORDS: [&str; 10] = [
    "must",
    "never",
    "always",
    "only",
    "shall",
    "invariant",
    "require",
    "requires",
    "required",
    "cannot",
];
const NEGATIONS: [&str; 9] = [
    "no", "not", "none", "denied", "deny", "without", "never", "rejected", "declined",
];
const SECRET_MARKERS: [&str; 10] = [
    "secret",
    "passw",
    "token",
    "credential",
    "apikey",
    "api_key",
    "private_key",
    "bearer",
    "sk-",
    "akia",
];

/// The decision identifiers in a line, as `(byte offset, canonical form)`: `ADR 0028` or
/// `Decision A14`, never a longer word or number.
fn cites(line: &str) -> Vec<(usize, String)> {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut found = Vec::new();
    for (word, adr) in [("adr", true), ("decision", false)] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let (start, end) = (from + at, from + at + word.len());
            from = end;
            if (start > 0 && word_byte(bytes[start - 1])) || !matches!(bytes.get(end), Some(b' ' | b'-')) {
                continue;
            }
            let mut at = end + 1;
            let mut letter = String::new();
            if !adr
                && bytes.get(at).is_some_and(u8::is_ascii_lowercase)
                && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
            {
                letter.push(bytes[at].to_ascii_uppercase() as char);
                at += 1;
            }
            let digits = bytes[at..].iter().take_while(|b| b.is_ascii_digit()).count();
            let sized = if adr { (2..=5).contains(&digits) } else { (1..=3).contains(&digits) };
            if !sized || bytes.get(at + digits).is_some_and(|b| word_byte(*b)) {
                continue;
            }
            let number = &lower[at..at + digits];
            found.push((
                start,
                if adr { format!("ADR {number}") } else { format!("Decision {letter}{number}") },
            ));
        }
    }
    found.sort();
    found
}

/// Relative Markdown link targets of a line that name a decision file, with any fragment.
fn links(line: &str, dir: &str) -> Vec<(String, Option<String>)> {
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        let (target, fragment) = match rest[..end].split_once('#') {
            Some((target, fragment)) => (target, Some(fragment.to_ascii_lowercase())),
            None => (&rest[..end], None),
        };
        if target.is_empty() || target.contains("://") || target.starts_with(['/', '#']) || !is_prose(target) {
            continue;
        }
        let mut parts: Vec<&str> = if dir.is_empty() { Vec::new() } else { dir.split('/').collect() };
        for part in target.split('/') {
            match part {
                "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        parts.clear();
                        break;
                    }
                }
                other => parts.push(other),
            }
        }
        let path = parts.join("/");
        let decision_file = path
            .to_ascii_lowercase()
            .split(['/', '-', '_', '.'])
            .any(|word| matches!(word, "adr" | "adrs" | "decision" | "decisions" | "rfc"));
        let link = (path, fragment.filter(|f| !f.is_empty()));
        if decision_file && safe_path(&link.0) && !found.contains(&link) {
            found.push(link);
        }
    }
    found
}

pub(super) fn fence(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("```") || line.starts_with("~~~")
}

pub(super) fn secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    SECRET_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// A backticked code name: snake case, camel case or a `::` path, with nothing credential-like.
fn identifier(token: &str) -> bool {
    let last = token.rsplit("::").next().unwrap_or(token);
    let bytes = last.as_bytes();
    (3..=64).contains(&token.len())
        && !secret(token)
        && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
        && token.split("::").all(|part| {
            part.bytes().next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_') && !part.contains(':')
        })
        && bytes.len() >= 3
        && token.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !(token.len() >= 16 && token.bytes().all(|b| b.is_ascii_hexdigit()))
        && (token.contains("::")
            || last.contains('_')
            || (bytes.iter().skip(1).any(u8::is_ascii_uppercase) && bytes.iter().any(u8::is_ascii_lowercase)))
}

/// Unqualified backticked names only: a qualified path names no single definition.
fn backticked(line: &str) -> Vec<String> {
    line.split('`')
        .skip(1)
        .step_by(2)
        .filter(|token| identifier(token) && !token.contains("::"))
        .map(str::to_owned)
        .collect()
}

fn exception(line: &str) -> bool {
    ["exception", "exceptions", "except"].iter().any(|word| has_term(line, word))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exception {
    Proposed,
    Granted,
}

/// A negated or hedged exception line is not reported: it may be denied.
fn exception_kind(line: &str) -> Option<Exception> {
    if NEGATIONS.iter().any(|word| has_term(line, word)) {
        return None;
    }
    let proposed = ["proposed", "requested", "pending"].iter().any(|word| has_term(line, word));
    Some(if proposed { Exception::Proposed } else { Exception::Granted })
}

fn invariant(line: &str) -> bool {
    INVARIANT_WORDS.iter().any(|word| has_term(line, word))
        || ((has_term(line, "do") || has_term(line, "does")) && has_term(line, "not"))
}

/// The first decision identifier after "superseded by" on a marker line.
fn superseded_by(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let at = lower.find("superseded by")? + "superseded by".len();
    cites(&line[at..]).into_iter().next().map(|(_, id)| id)
}

/// A heading title as a link fragment: lowercase words joined by hyphens.
fn slug(title: &str) -> String {
    title
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// A real definition line of `name`: a Rust item keyword, not a comment or a use.
fn defines(line: &str, name: &str) -> bool {
    let mut rest = line.trim();
    loop {
        let before = rest;
        for prefix in ["pub(crate) ", "pub(super) ", "pub(self) ", "pub ", "async ", "unsafe "] {
            rest = rest.strip_prefix(prefix).unwrap_or(rest);
        }
        if rest.len() == before.len() {
            break;
        }
    }
    if let Some(after) = rest.strip_prefix("const fn ") {
        rest = after;
    }
    ["fn ", "struct ", "enum ", "trait ", "type ", "const ", "static ", "mod ", "union "]
        .iter()
        .find_map(|keyword| rest.strip_prefix(keyword))
        .and_then(|after| after.trim_start().strip_prefix(name))
        .is_some_and(|tail| tail.bytes().next().is_none_or(|b| !word_byte(b)))
}

/// One document, parsed once.
struct Parsed {
    lines: Vec<String>,
    fenced: Vec<bool>,
    headings: Vec<(u32, usize)>,
    /// The link fragment of each heading, in step with `headings`.
    slugs: Vec<String>,
    /// Lines that name a decision: a heading's identifiers, or the identifier a line starts with.
    anchors: Vec<(u32, Option<usize>, Vec<String>)>,
    markers: Vec<(u32, Status)>,
    open: Vec<(u32, u32)>,
}

impl Parsed {
    fn new(text: &str, budget: &ScanBudget<'_>) -> Option<Self> {
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let mut fenced = vec![false; lines.len()];
        let (mut headings, mut slugs, mut anchors) = (Vec::new(), Vec::new(), Vec::new());
        let mut inside = false;
        for item in budget.iter(lines.iter().enumerate()) {
            let (index, raw) = item.ok()?;
            let number = index as u32 + 1;
            if fence(raw) {
                inside = !inside;
                fenced[index] = true;
                continue;
            }
            if inside {
                fenced[index] = true;
                continue;
            }
            let line = raw.trim();
            if let Some((level, title)) = heading(line) {
                headings.push((number, level));
                slugs.push(slug(title));
                let ids: Vec<String> = cites(title).into_iter().map(|(_, id)| id).collect();
                if !ids.is_empty() {
                    anchors.push((number, Some(level), ids));
                }
            } else if !line.starts_with('|') {
                let body = block_text(line).trim_start_matches(['*', '_']);
                if let Some((0, id)) = cites(body).into_iter().next() {
                    anchors.push((number, None, vec![id]));
                }
            }
        }
        let (markers, open) = statuses(text);
        Some(Self { lines, fenced, headings, slugs, anchors, markers, open })
    }

    fn end_of(&self, line: u32, level: Option<usize>) -> u32 {
        let next_heading = self
            .headings
            .iter()
            .find(|(at, deeper)| *at > line && level.is_none_or(|own| *deeper <= own))
            .map(|(at, _)| at - 1);
        let next_anchor = level
            .is_none()
            .then(|| self.anchors.iter().find(|(at, ..)| *at > line).map(|(at, ..)| at - 1))
            .flatten();
        [next_heading, next_anchor].into_iter().flatten().min().unwrap_or(self.lines.len() as u32)
    }

    fn open_at(&self, line: u32) -> Option<u32> {
        self.open.iter().find(|(start, stop)| (*start..=*stop).contains(&line)).map(|(start, _)| *start)
    }
}

enum Label {
    Decision(String),
    File,
}

struct Row {
    label: Label,
    path: String,
    line: u32,
    status: Option<(u32, Status)>,
    superseded_by: Option<String>,
    open: Option<u32>,
    exceptions: Vec<(u32, Exception)>,
    invariants: Vec<(u32, String)>,
}

impl Row {
    fn governing(&self) -> bool {
        self.open.is_none() && self.status.is_some_and(|(_, status)| status.accepted())
    }
}

/// The row of one decision. Its status comes from its own body only, up to the next heading or
/// decision; exceptions and invariants come from its sections, up to the next decision.
fn row_of(parsed: &Parsed, path: &str, label: Label, line: u32, level: Option<usize>) -> Row {
    let total = parsed.lines.len() as u32;
    let next_anchor = parsed.anchors.iter().map(|(at, ..)| *at).find(|at| *at > line);
    let next_heading = parsed.headings.iter().map(|(at, _)| *at).find(|at| *at > line);
    let direct_end = [next_anchor, next_heading].into_iter().flatten().min().map_or(total, |at| at - 1);
    let end = parsed.end_of(line, level).min(next_anchor.map_or(total, |at| at - 1));
    let within: Vec<(u32, Status)> =
        parsed.markers.iter().copied().filter(|(at, _)| (line..=direct_end).contains(at)).collect();
    let status = match within.first() {
        Some((_, first)) if within.iter().all(|(_, status)| status == first) => nearest(&within, line),
        _ => None,
    };
    let superseded_by = match status {
        Some((at, Status::Superseded)) => superseded_by(&parsed.lines[at as usize - 1]),
        _ => None,
    };
    let open = parsed.open_at(line);
    let mut row = Row {
        label,
        path: path.to_owned(),
        line,
        status,
        superseded_by,
        open,
        exceptions: Vec::new(),
        invariants: Vec::new(),
    };
    for number in line + 1..=end {
        let index = number as usize - 1;
        let text = &parsed.lines[index];
        if parsed.fenced[index] || status.is_some_and(|(at, _)| at == number) || parsed.open_at(number) != open {
            continue;
        }
        if exception(text) {
            if row.exceptions.len() < MAX_EXCEPTIONS
                && let Some(kind) = exception_kind(text)
            {
                row.exceptions.push((number, kind));
            }
        } else if invariant(text) {
            for name in backticked(text) {
                if row.invariants.len() < MAX_INVARIANTS && !row.invariants.iter().any(|(_, known)| *known == name) {
                    row.invariants.push((number, name));
                }
            }
        }
    }
    row
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    path: String,
    fragment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Cited {
    doc: String,
    ids: Vec<String>,
    links: Vec<Link>,
    /// Citations beyond the decision bound, which are not examined.
    more: bool,
}

/// The decision identifiers and decision-file links on the observed lines of the document.
fn extract(doc: &str, text: &str, seen: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<Cited> {
    let dir = doc.rsplit_once('/').map_or("", |(dir, _)| dir);
    let (mut ids, mut linked) = (Vec::<String>::new(), Vec::<Link>::new());
    let (mut inside, mut more) = (false, false);
    for item in budget.iter(text.split('\n').enumerate()) {
        let (index, line) = item.ok()?;
        if fence(line) {
            inside = !inside;
            continue;
        }
        if inside || !seen.contains(&(index as u32 + 1)) {
            continue;
        }
        for (_, id) in cites(line) {
            if ids.contains(&id) {
                continue;
            }
            if ids.len() + linked.len() >= MAX_DECISIONS {
                more = true;
            } else {
                ids.push(id);
            }
        }
        for (path, fragment) in links(line, dir) {
            let link = Link { path, fragment };
            if linked.contains(&link) {
                continue;
            }
            if ids.len() + linked.len() >= MAX_DECISIONS {
                more = true;
            } else {
                linked.push(link);
            }
        }
    }
    (!ids.is_empty() || !linked.is_empty()).then_some(Cited { doc: doc.to_owned(), ids, links: linked, more })
}

fn open_files<'a>(root: &Path, budget: &ScanBudget<'a>) -> Option<Evidence<'a>> {
    Evidence::open(
        root,
        budget.token(),
        ReadLimits { files: MAX_FILES, file_bytes: MAX_DOC_BYTES, total_bytes: 8 * MAX_DOC_BYTES },
    )
    .ok()
}

/// The proposal document, its text and the lines the agent observed of it.
fn proposal(
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    returned: &[Observation],
) -> Option<(String, String, BTreeSet<u32>)> {
    let doc = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc).cloned().collect();
    let text = files.load(&doc).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let seen = generated::observed_lines(&text, &observed)?;
    Some((doc, text, seen))
}

fn cited(root: &Path, returned: &[Observation], budget: &ScanBudget<'_>) -> Option<Cited> {
    let mut files = open_files(root, budget)?;
    let (doc, text, seen) = proposal(&mut files, budget, returned)?;
    extract(&doc, &text, &seen, budget)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Lookup {
    Found { path: String, line: u32 },
    NoImplementation,
}

enum Site {
    Found(String, u32),
    NoImplementation,
    Omitted,
}

#[derive(Clone)]
struct Shared {
    root: PathBuf,
    style: CitationStyle,
    prefix: bool,
    limit: usize,
    returned: Vec<Observation>,
    cited: Cited,
    candidates: Vec<(String, Vec<String>)>,
}

struct Resolved {
    /// Invariant names still to look up, at most `MAX_LOOKUPS`.
    identifiers: Vec<String>,
    fact: VerifiedFact,
}

/// Reads and parses a document once; `None` refuses the whole resolution.
fn ensure(
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    docs: &mut BTreeMap<String, Option<Parsed>>,
    path: &str,
) -> Option<()> {
    if docs.contains_key(path) {
        return Some(());
    }
    let parsed = if safe_path(path) && is_prose(path) {
        match files.load(path).ok()? {
            Some(text) => {
                budget.charge_bytes(text.len()).ok()?;
                Some(Parsed::new(&text, budget)?)
            }
            None => None,
        }
    } else {
        None
    };
    docs.insert(path.to_owned(), parsed);
    Some(())
}

fn cite(path: &str, line: u32, style: CitationStyle) -> Option<Guarded<String>> {
    render_citation(path, Some(LineAnchor { first: u64::from(line), through: None, outside: false }), style)
}

/// A canonical decision identifier (`ADR 0028`, `Decision A14`): the fixed kind word, then its
/// number as a guarded value.
fn push_id(out: &mut FactText, id: &str) -> Option<()> {
    let (kind, number) = id.split_once(' ')?;
    out.literal(match kind {
        "ADR" => "ADR ",
        "Decision" => "Decision ",
        _ => return None,
    })?;
    out.push(&render_token(TokenKind::Value, number)?)
}

fn write_row(out: &mut FactText, row: &Row, sites: &[(String, Site)], style: CitationStyle) -> Option<()> {
    out.literal("\n- ")?;
    match &row.label {
        Label::Decision(id) => push_id(out, id)?,
        Label::File => out.push(&render_token(TokenKind::Path, &row.path)?)?,
    }
    out.literal(" ")?;
    out.push(&cite(&row.path, row.line, style)?)?;
    out.literal(": ")?;
    match row.status {
        Some((at, Status::Superseded)) => {
            out.literal("superseded")?;
            if let Some(by) = &row.superseded_by {
                out.literal(" by ")?;
                push_id(out, by)?;
            }
            out.literal(" (marker ")?;
            out.push(&cite(&row.path, at, style)?)?;
            out.literal("), so it cannot block")?;
        }
        Some((at, status)) => {
            out.literal(status.word())?;
            out.literal(" (marker ")?;
            out.push(&cite(&row.path, at, style)?)?;
            out.literal(")")?;
        }
        None => out.literal("no status marker")?,
    }
    if let Some(at) = row.open {
        out.literal("; inside open questions (")?;
        out.push(&cite(&row.path, at, style)?)?;
        out.literal(")")?;
    }
    if row.governing() {
        for (at, kind) in &row.exceptions {
            out.literal(match kind {
                Exception::Proposed => "\n  proposed exception at ",
                Exception::Granted => "\n  accepted exception at ",
            })?;
            out.push(&cite(&row.path, *at, style)?)?;
        }
        for (at, name) in &row.invariants {
            let Some((_, site)) = sites.iter().find(|(known, _)| known == name) else { continue };
            if matches!(site, Site::Omitted) {
                continue;
            }
            out.literal("\n  invariant ")?;
            out.push(&cite(&row.path, *at, style)?)?;
            out.literal(" names `")?;
            out.push(&render_token(TokenKind::Identifier, name)?)?;
            match site {
                Site::Found(path, line) => {
                    out.literal("`; implementation ")?;
                    out.push(&cite(path, *line, style)?)?;
                }
                _ => out.literal("`; no implementation found")?,
            }
        }
    }
    Some(())
}

/// Resolves the cited decisions against the working folder. Every read goes through one evidence
/// set that is verified again before the fact is returned.
fn resolve(shared: &Shared, lookups: &[(String, Lookup)], budget: &ScanBudget<'_>) -> Option<Resolved> {
    let mut files = open_files(&shared.root, budget)?;
    let (doc_path, text, seen) = proposal(&mut files, budget, &shared.returned)?;
    if doc_path != shared.cited.doc || extract(&doc_path, &text, &seen, budget)? != shared.cited {
        return None;
    }
    let mut docs = BTreeMap::from([(doc_path.clone(), Some(Parsed::new(&text, budget)?))]);
    let cited = &shared.cited;
    let mut rows: Vec<Row> = Vec::new();
    let mut unresolved: Vec<(bool, String)> = Vec::new();
    for id in &cited.ids {
        let mut paths: Vec<String> = shared
            .candidates
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, paths)| paths.clone())
            .unwrap_or_default();
        paths.truncate(MAX_CANDIDATES);
        paths.push(doc_path.clone());
        let mut unique: Vec<String> = Vec::new();
        for path in paths {
            if !unique.contains(&path) {
                unique.push(path);
            }
        }
        let (mut marked, mut unmarked) = (Vec::new(), Vec::new());
        for path in &unique {
            ensure(&mut files, budget, &mut docs, path)?;
            let Some(parsed) = docs.get(path.as_str()).and_then(Option::as_ref) else { continue };
            for anchor in budget.iter(parsed.anchors.iter()) {
                let (line, level, named) = anchor.ok()?;
                if named.contains(id) {
                    let row = row_of(parsed, path, Label::Decision(id.clone()), *line, *level);
                    if row.status.is_some() { marked.push(row) } else { unmarked.push(row) }
                }
            }
        }
        // Two marked definitions compete; the first one is not chosen over the other.
        match (marked.len(), unmarked.into_iter().next()) {
            (1, _) => rows.extend(marked),
            (0, Some(row)) => rows.push(row),
            _ => unresolved.push((false, id.clone())),
        }
    }
    for link in &cited.links {
        ensure(&mut files, budget, &mut docs, &link.path)?;
        let Some(parsed) = docs.get(link.path.as_str()).and_then(Option::as_ref) else {
            unresolved.push((true, link.path.clone()));
            continue;
        };
        let target = match &link.fragment {
            Some(fragment) => {
                let hits: Vec<usize> =
                    parsed.slugs.iter().enumerate().filter(|(_, slug)| *slug == fragment).map(|(n, _)| n).collect();
                match hits.as_slice() {
                    [n] => Some((parsed.headings[*n].0, Some(parsed.headings[*n].1))),
                    _ => None,
                }
            }
            None if parsed.anchors.len() > 1 => None,
            None => Some((parsed.headings.first().map_or(1, |(at, _)| *at), None)),
        };
        match target {
            Some((line, level)) => rows.push(row_of(parsed, &link.path, Label::File, line, level)),
            None => unresolved.push((true, link.path.clone())),
        }
    }
    if rows.is_empty() || rows.iter().all(|row| row.status.is_none()) {
        return None;
    }
    let mut identifiers: Vec<String> = Vec::new();
    for name in rows.iter().filter(|row| row.governing()).flat_map(|row| row.invariants.iter().map(|(_, name)| name)) {
        if !identifiers.contains(name) && identifiers.len() < MAX_LOOKUPS {
            identifiers.push(name.clone());
        }
    }
    let mut sites: Vec<(String, Site)> = Vec::new();
    for name in &identifiers {
        let site = match lookups.iter().find(|(known, _)| known == name) {
            Some((_, Lookup::NoImplementation)) => Site::NoImplementation,
            Some((_, Lookup::Found { path, line })) => {
                // The indexed line must still be a real definition of the name in the working file.
                let held = if safe_path(path) && !is_prose(path) {
                    match files.load(path).ok()? {
                        Some(source) => {
                            budget.charge_bytes(source.len()).ok()?;
                            (*line as usize)
                                .checked_sub(1)
                                .and_then(|at| source.lines().nth(at))
                                .is_some_and(|text| defines(text, name))
                        }
                        None => false,
                    }
                } else {
                    false
                };
                if held { Site::Found(path.clone(), *line) } else { Site::Omitted }
            }
            None => Site::Omitted,
        };
        sites.push((name.clone(), site));
    }
    let style = shared.style;
    let kept: Vec<&Row> =
        rows.iter().filter(|row| write_row(&mut FactText::new(shared.limit), row, &sites, style).is_some()).collect();
    if kept.is_empty() {
        return None;
    }
    let mut out = FactText::new(shared.limit);
    out.literal("Decisions cited by the proposal")?;
    if shared.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal(": ")?;
    out.push(&render_token(TokenKind::Value, &kept.len().to_string())?)?;
    out.literal(" resolved.")?;
    for row in &kept {
        write_row(&mut out, row, &sites, style)?;
    }
    // Unresolved links are guarded paths; unresolved identifiers keep their fixed kind word and a
    // guarded number. Names that fail their guard are left out, as before.
    let names: Vec<&(bool, String)> = unresolved
        .iter()
        .filter(|(path, name)| {
            if *path {
                render_token(TokenKind::Path, name).is_some()
            } else {
                push_id(&mut FactText::new(shared.limit), name).is_some()
            }
        })
        .collect();
    if !names.is_empty() {
        out.literal("\nNot resolved: ")?;
        for (index, (path, name)) in names.iter().enumerate() {
            if index > 0 {
                out.literal(", ")?;
            }
            if *path {
                out.push(&render_token(TokenKind::Path, name)?)?;
            } else {
                push_id(&mut out, name)?;
            }
        }
        out.literal(".")?;
    }
    if cited.more {
        out.literal("\nFurther citations were not examined (limit six).")?;
    }
    let fact = out.finish(files.verify_cited(&shared.root)?)?;
    Some(Resolved { identifiers, fact })
}

/// Markdown files returned for one search, at most `MAX_CANDIDATES`.
pub(super) fn indexed_markdown(reply: &Value) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for path in reply
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("path")?.as_str())
    {
        if is_prose(path) && safe_path(path) && !found.iter().any(|known| known == path) {
            found.push(path.to_owned());
        }
    }
    found.truncate(MAX_CANDIDATES);
    found
}

/// The unique non-test definition of a name in a definition search reply. `None` omits the name:
/// a full result page, several definitions or an unreadable hit make the owner ambiguous.
fn lookup_of(reply: &Value) -> Option<Lookup> {
    let results = reply.get("results")?.as_array()?;
    if results.len() >= DEFINITION_LIMIT {
        return None;
    }
    let mut found = None;
    for item in results {
        if item.get("kind").and_then(Value::as_str) != Some("definition")
            || item.get("role").and_then(Value::as_str) == Some("test")
        {
            continue;
        }
        let path = item.get("path")?.as_str()?;
        let line = u32::try_from(item.get("line")?.as_u64()?).ok()?;
        if found.replace(Lookup::Found { path: path.to_owned(), line }).is_some() {
            return None;
        }
    }
    Some(found.unwrap_or(Lookup::NoImplementation))
}

/// Whether this event may start a proposal review: the switch and a prose read. The open request
/// is the installed `ProposalCheck` slot.
fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_proposal_decisions && returned.iter().any(|o| is_prose(&o.path) && safe_path(&o.path))
}

/// One bounded index search. `None` means the window closed or the read failed.
pub(super) async fn find(
    cx: &Context<'_>,
    index: &str,
    query: &str,
    kind: &str,
    limit: usize,
    deadline: Instant,
) -> Option<Option<Value>> {
    if Instant::now() >= deadline {
        return None;
    }
    let mut arguments = Map::new();
    arguments.insert("query".into(), json!(query));
    arguments.insert("kind".into(), json!(kind));
    arguments.insert("limit".into(), json!(limit));
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(false));
    let remaining = deadline.saturating_duration_since(Instant::now());
    let response = read_within(cx, index, "airk_find_code", arguments, remaining).await?;
    Some(tool_reply(&response, FIND_SCHEMA))
}

async fn pass(job: &mut Resolution, shared: &Shared, lookups: Vec<(String, Lookup)>) -> Option<Resolved> {
    let shared = shared.clone();
    job.blocking(ScanLimits { matches: SCAN_MATCHES, bytes: SCAN_BYTES }, move |budget| {
        resolve(&shared, &lookups, budget)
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
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::ProposalCheck, root)?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, returned) {
            return None;
        }
        slot.id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, Duration::from_millis(100)) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let observed = returned.to_vec();
    let found = {
        let (root_path, observed) = (root_path.clone(), observed.clone());
        job.blocking(ScanLimits { matches: SCAN_MATCHES, bytes: SCAN_BYTES }, move |budget| {
            cited(&root_path, &observed, budget)
        })
        .await
    };
    let Ok(Some(cited)) = found else { return nothing() };
    // A search that fails or runs out of time is not the same as one that finds nothing.
    let mut candidates = Vec::new();
    for id in &cited.ids {
        let Ok(Some(Some(reply))) = job
            .search(Box::pin(find(cx, index, id, "text", SEARCH_LIMIT, cutoff)))
            .await
        else {
            return nothing();
        };
        candidates.push((id.clone(), indexed_markdown(&reply)));
    }
    let shared = Shared {
        root: root_path,
        style: if cx.wording.wiki { CitationStyle::Wiki } else { CitationStyle::Code },
        prefix: cx.wording.prefix,
        limit: cx.wording.max_bytes,
        returned: observed,
        cited,
        candidates,
    };
    let Some(first) = pass(&mut job, &shared, Vec::new()).await else { return nothing() };
    let prepared = if first.identifiers.is_empty() {
        first.fact
    } else {
        let mut lookups = Vec::new();
        for name in &first.identifiers {
            let Ok(Some(Some(reply))) =
                job.search(Box::pin(find(cx, index, name, "definition", DEFINITION_LIMIT, cutoff))).await
            else {
                return nothing();
            };
            if let Some(lookup) = lookup_of(&reply) {
                lookups.push((name.clone(), lookup));
            }
        }
        let Some(second) = pass(&mut job, &shared, lookups).await else { return nothing() };
        second.fact
    };
    let digest = framed_digest(
        b"proposal-decisions/2",
        &[index.as_bytes(), prepared.root().as_os_str().as_encoded_bytes(), prepared.text().as_bytes()],
    );
    let fact = format!("proposals:{digest}");
    let reply = admit_after_read(cx, &fact, prepared, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::ProposalCheck, root).is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late { HookReply::nothing(HookReason::NothingToAdd) } else { reply }))
}

#[cfg(test)]
mod tests;

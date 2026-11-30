// SPDX-License-Identifier: Apache-2.0
//! N29, decision A49: state each plan item's prerequisites, their status and completion condition.
//!
//! After an explicit `plan_implementation` request and a completed read of a Markdown plan, roadmap
//! or contract document, the lines of the returned span are scanned mechanically for items that
//! carry an identifier (a table row, a list or checklist item or a heading) and for their positive
//! dependency cues from a closed set: "after", "depends on", "requires", "blocked by", "following"
//! and "once". The identifiers after a cue are the item's prerequisites. A negated, quoted or
//! over-long dependency clause is ambiguous and delivers nothing. Each prerequisite is resolved in
//! the same document, then in at most four prose documents that an index search for the identifier
//! returned (at most four searches), to:
//!
//! - a status: a checkbox, a done, complete or accepted word, or an open, pending or incomplete word
//!   on the defining line. A negated or rejected line, or one that holds both, is unmarked;
//! - whether the defining line states a completion condition: a positive verification cue (passes,
//!   test, receipt, verified, merged or released) within a short distance of a path or a backticked
//!   name, with no negation on the line. A condition in other words is not detected.
//!
//! An identifier defined more than once in the documents of one precedence, or whose candidate
//! documents exceed the read bound, is reported as ambiguous or not established, never as a status.
//! Every search runs inside one resolution; the plan and every document read after the searches are
//! reopened through the rooted reader, so an unreadable, missing, over-bound or changed file
//! delivers nothing. Output holds item identifiers, paths, lines and closed words, never prose. A
//! duration stated as a number of days, weeks or hours is called an estimate unless that same line
//! pairs it with a measured cue and no estimate cue. The plan's order is kept; the hook never
//! reorders items and never proposes a duration.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{Markers, Status, statuses};
use super::evidence::{Evidence, ReadLimits};
use super::layout;
use super::proposals;
use super::render::{CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token};
use super::{Context, HookReason, HookReply, admit_after_read, generated};
use airk_core::agent_assist::{
    hook::Observation,
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;
use tokio::time::Instant;

const MAX_ITEMS: usize = 200;
const MAX_DEPENDENTS: usize = 8;
const MAX_DEPS: usize = 6;
const MAX_OWN_IDS: usize = 4;
const MAX_DOCS: usize = 4;
const MAX_SEARCHES: usize = 4;
const SEARCH_LIMIT: usize = 8;
const MAX_DURATIONS: usize = 3;
const MAX_LINES: usize = 60_000;
const SCAN: ScanLimits = ScanLimits { matches: 2 * MAX_LINES + 4096, bytes: 8 * 1024 * 1024 };
const DOC_READS: ReadLimits = ReadLimits { files: 1, file_bytes: MAX_DOC_BYTES, total_bytes: MAX_DOC_BYTES };
const FETCH_READS: ReadLimits = ReadLimits {
    files: 1 + MAX_DOCS,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: (1 + MAX_DOCS as u64) * MAX_DOC_BYTES,
};
const CUES: [&str; 7] = ["depends on", "blocked by", "requires", "require", "following", "after", "once"];
const CONDITION_CUES: [&str; 9] =
    ["passes", "pass", "test", "tests", "receipt", "receipts", "verified", "merged", "released"];
const NEGATIONS: [&str; 17] = [
    "not", "no", "never", "without", "cannot", "nor", "neither", "none", "nothing", "unless", "instead",
    "rejected", "declined", "withdrawn", "superseded", "cancelled", "canceled",
];
const MEASURED_BEFORE: [&str; 4] = ["took", "elapsed", "measured", "recorded"];
const MEASURED_AFTER: [&str; 4] = ["measured", "elapsed", "recorded", "actual"];
const ESTIMATE_CUES: [&str; 11] = [
    "estimate", "estimated", "estimates", "expect", "expected", "approx", "approximately", "about", "planned",
    "target", "forecast",
];
const UNITS: [&str; 6] = ["day", "days", "week", "weeks", "hour", "hours"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Done,
    Open,
    Unmarked,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Open => "open",
            Self::Unmarked => "unmarked",
        }
    }
}

struct Dep {
    id: String,
    cue: &'static str,
}

struct Item {
    line: u32,
    in_span: bool,
    ids: Vec<String>,
    state: State,
    condition: bool,
    deps: Vec<Dep>,
}

struct Scanned {
    items: Vec<Item>,
    /// Lines of the span that state a duration with no same-line measurement.
    durations: Vec<u32>,
    more_durations: bool,
}

struct Plan {
    doc: String,
    digest: String,
    items: Vec<Item>,
    durations: Vec<u32>,
    more_durations: bool,
    /// Prerequisites the read document does not define, in order of appearance.
    unresolved: Vec<String>,
}

/// What the searches returned for the prerequisites that the read document leaves unresolved.
#[derive(Default)]
struct Candidates {
    /// The prose documents of each searched identifier, in index order.
    docs: BTreeMap<String, Vec<String>>,
}

enum Found<'a> {
    Def(&'a str, &'a Item),
    Ambiguous,
    NotEstablished,
    Missing,
}

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

/// An item identifier as guarded tokens: `Step` is fixed text before its number; a code
/// identifier such as `SEC-3` is a value. Each part keeps the value guard.
fn push_id(out: &mut FactText, id: &str) -> Option<()> {
    match id.strip_prefix("Step ") {
        Some(number) => {
            out.literal("Step ")?;
            out.push(&render_token(TokenKind::Value, number)?)
        }
        None => out.push(&render_token(TokenKind::Value, id)?),
    }
}

fn code_id(word: &str) -> bool {
    (2..=16).contains(&word.len())
        && word.as_bytes()[0].is_ascii_uppercase()
        && word.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        && word.bytes().any(|b| b.is_ascii_digit())
}

fn step_number<'a>(word: &str, next: Option<&&'a str>) -> Option<&'a str> {
    next.copied().filter(|n| word.eq_ignore_ascii_case("step") && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The identifier tokens of a text: `SEC-3`, `R-12`, and "Step 4" in any case as `Step 4`. `None`
/// when more than `limit` distinct identifiers appear.
fn id_tokens(text: &str, limit: usize) -> Option<Vec<String>> {
    let words: Vec<&str> = text
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .map(|w| w.trim_matches('-'))
        .filter(|w| !w.is_empty())
        .collect();
    let mut found: Vec<String> = Vec::new();
    for (at, word) in words.iter().enumerate() {
        let id = if code_id(word) {
            (*word).to_owned()
        } else if let Some(number) = step_number(word, words.get(at + 1)) {
            format!("Step {number}")
        } else {
            continue;
        };
        if !found.contains(&id) {
            if found.len() >= limit {
                return None;
            }
            found.push(id);
        }
    }
    Some(found)
}

fn list_text(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|marker| line.strip_prefix(marker)) {
        return Some(rest.trim_start());
    }
    let (number, rest) = line.split_once(['.', ')'])?;
    (!number.is_empty() && number.len() <= 3 && number.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with(' '))
        .then(|| rest.trim_start())
}

fn separator(line: &str) -> bool {
    line.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '))
}

/// The identifiers an item names at its start, such as `P1 \u{b7} Step 4` or `R-12:`, after any
/// anchor and emphasis. Reading stops at the first word that is not part of the identifier. `None`
/// when more than `MAX_OWN_IDS` are named.
fn own_ids(text: &str) -> Option<Vec<String>> {
    let mut plain = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if tag => {}
            '*' | '`' | '[' | ']' => plain.push(' '),
            _ => plain.push(c),
        }
    }
    let words: Vec<&str> = plain
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",.:;()".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let mut found: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(word) = words.get(at) {
        let id = if code_id(word) {
            (*word).to_owned()
        } else if let Some(number) = step_number(word, words.get(at + 1)) {
            at += 1;
            format!("Step {number}")
        } else if !found.is_empty() && matches!(*word, "\u{b7}" | "-" | "\u{2013}" | "\u{2014}" | "/") {
            at += 1;
            continue;
        } else {
            break;
        };
        if !found.contains(&id) {
            if found.len() >= MAX_OWN_IDS {
                return None;
            }
            found.push(id);
        }
        at += 1;
    }
    Some(found)
}

/// The part of a line that names the item: a table row's first cell, a heading or a list item
/// without its checkbox. `None` for any other line.
fn region(line: &str) -> Option<&str> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('|') {
        return (!separator(line)).then(|| rest.split('|').next().unwrap_or(""));
    }
    if let Some((_, title)) = super::definitions::heading(line) {
        return Some(title);
    }
    let text = list_text(line)?;
    let text = ["[x] ", "[X] ", "[ ] "].iter().find_map(|box_| text.strip_prefix(box_)).unwrap_or(text);
    Some(text)
}

fn checkbox(line: &str) -> Option<State> {
    let text = list_text(line.trim())?;
    if text.starts_with("[x] ") || text.starts_with("[X] ") {
        Some(State::Done)
    } else if text.starts_with("[ ] ") {
        Some(State::Open)
    } else {
        None
    }
}

fn words_of(lower: &str) -> Vec<&str> {
    lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '\'' || c == '\u{2019}')).filter(|w| !w.is_empty()).collect()
}

/// Whether a lower-case text carries a negation or a rejection.
fn negated(lower: &str) -> bool {
    lower.contains("n't")
        || lower.contains("n\u{2019}t")
        || lower.contains("not yet")
        || words_of(lower).iter().any(|w| NEGATIONS.contains(w))
}

/// The text that can state a status: every list or heading line, and only the short cells (three
/// words or fewer, after the first) of a table row, because a longer cell is prose.
fn status_text(line: &str) -> String {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') {
        return trimmed.to_ascii_lowercase();
    }
    trimmed
        .trim_matches('|')
        .split('|')
        .skip(1)
        .filter(|cell| cell.split_whitespace().count() <= 3)
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn state_of(line: &str, number: u32, markers: &Markers) -> State {
    if let Some(state) = checkbox(line) {
        return state;
    }
    let lower = line.to_ascii_lowercase();
    let cells = status_text(line);
    let words = words_of(&cells);
    let has = |set: &[&str]| words.iter().any(|w| set.contains(w));
    let mut done = has(&["done", "complete", "completed", "accepted"]);
    let mut open = has(&["open", "pending", "incomplete", "todo"]);
    let mut other = false;
    for (at, status) in markers {
        if *at == number {
            match status {
                Status::Accepted | Status::Decided => done = true,
                Status::Proposed | Status::Draft => open = true,
                _ => other = true,
            }
        }
    }
    match (done, open) {
        _ if negated(&lower) || other => {
            if open && !done { State::Open } else { State::Unmarked }
        }
        (true, false) => State::Done,
        (false, true) => State::Open,
        _ => State::Unmarked,
    }
}

/// A byte offset in the lower-case line at which a word starts, and the word.
fn word_offsets(lower: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut start: Option<usize> = None;
    for (at, c) in lower.char_indices() {
        let word = c.is_ascii_alphanumeric() || c == '\'' || c == '\u{2019}';
        match (word, start) {
            (true, None) => start = Some(at),
            (false, Some(begin)) => {
                found.push((begin, &lower[begin..at]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(begin) = start {
        found.push((begin, &lower[begin..]));
    }
    found
}

fn path_word(word: &str) -> bool {
    let word = word.trim_matches(|c: char| ",;()".contains(c));
    let path = word.rsplit_once(':').map_or(word, |(path, line)| {
        if !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit() || b == b'-') { path } else { word }
    });
    !path.is_empty()
        && !path.starts_with("http")
        && (path.contains('/')
            || path.rsplit_once('.').is_some_and(|(stem, ext)| {
                !stem.is_empty() && (1..=5).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphabetic())
            }))
}

/// The byte offsets of the targets a verification can name: a backticked span or a path.
fn targets(line: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut offset = 0;
    for (index, part) in line.split('`').enumerate() {
        if index % 2 == 1 && !part.trim().is_empty() {
            found.push(offset);
        } else if index % 2 == 0 {
            let mut at = 0;
            for word in part.split_whitespace() {
                let start = part[at..].find(word).map_or(at, |n| at + n);
                if path_word(word) {
                    found.push(offset + start);
                }
                at = start + word.len();
            }
        }
        offset += part.len() + 1;
    }
    found
}

/// A positive verification cue within sixty bytes of a path or backticked name, with no negation
/// anywhere on the line.
fn condition(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if negated(&lower) {
        return false;
    }
    let targets = targets(line);
    word_offsets(&lower)
        .iter()
        .filter(|(_, word)| CONDITION_CUES.contains(word))
        .any(|(at, _)| targets.iter().any(|t| at.abs_diff(*t) <= 60))
}

/// The prerequisites named after each positive dependency cue. `None` when a clause with a
/// prerequisite is negated or quoted, or names more than `MAX_DEPS`.
fn deps_of(line: &str, own: &[String]) -> Option<Vec<Dep>> {
    let lower = line.to_ascii_lowercase();
    let mut hits: Vec<(usize, &'static str)> = Vec::new();
    for cue in CUES {
        for (at, _) in lower.match_indices(cue) {
            let before = lower[..at].chars().next_back();
            let after = lower[at + cue.len()..].chars().next();
            if !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric()) {
                hits.push((at, cue));
            }
        }
    }
    hits.sort_unstable();
    let mut found: Vec<Dep> = Vec::new();
    for (index, (at, cue)) in hits.iter().enumerate() {
        // A cue governs the text up to the next cue, the end of its sentence or its table cell.
        let start = at + cue.len();
        let next = hits.get(index + 1).map_or(line.len(), |(next, _)| *next);
        let rest = &line[start..next.max(start)];
        let rest = &rest[..rest.find([';', '|']).unwrap_or(rest.len())];
        let rest = rest.split(". ").next().unwrap_or(rest);
        let ids: Vec<String> = id_tokens(rest, MAX_DEPS + 1)?.into_iter().filter(|id| !own.contains(id)).collect();
        if ids.is_empty() {
            continue;
        }
        let lead = lower[..*at].rfind([';', '|']).map_or(0, |n| n + 1);
        let lead = lower[lead..*at].rfind(". ").map_or(lead, |n| lead + n + 2);
        let quoted = lower[..*at].bytes().filter(|b| matches!(b, b'`' | b'"')).count() % 2 == 1;
        if quoted || negated(&lower[lead..start + rest.len()]) {
            return None;
        }
        for id in ids {
            if !found.iter().any(|dep| dep.id == id) {
                if found.len() >= MAX_DEPS {
                    return None;
                }
                found.push(Dep { id, cue });
            }
        }
    }
    Some(found)
}

fn duration_at(words: &[&str]) -> Option<usize> {
    (0..words.len().saturating_sub(1)).find(|k| {
        words[*k].bytes().any(|b| b.is_ascii_digit())
            && words[*k].bytes().all(|b| b.is_ascii_digit() || b == b'-')
            && UNITS.contains(&words[k + 1])
    })
}

/// A duration whose own number carries a measured cue right beside it, with no estimate cue,
/// negation or unknown on the line.
fn measured(words: &[&str], at: usize) -> bool {
    if words.iter().any(|w| ESTIMATE_CUES.contains(w) || *w == "unknown" || *w == "tbd") || negated(&words.join(" ")) {
        return false;
    }
    let before = &words[at.saturating_sub(3)..at];
    let after = &words[(at + 2).min(words.len())..(at + 4).min(words.len())];
    before.iter().any(|w| MEASURED_BEFORE.contains(w)) || after.iter().any(|w| MEASURED_AFTER.contains(w))
}

/// The items of a document outside code fences, comments, block quotes and templates. With a
/// span, only those lines are `in_span` and only their items carry dependencies.
fn scan(text: &str, span: Option<&BTreeSet<u32>>, budget: &ScanBudget<'_>) -> Option<Scanned> {
    let lay = layout::layout(text, MAX_LINES, |_| false, budget)?;
    let (markers, _) = statuses(text);
    let mut items: Vec<Item> = Vec::new();
    let mut durations: Vec<u32> = Vec::new();
    let mut more_durations = false;
    for (index, each) in budget.iter(lay.lines.iter().zip(&lay.meta)).enumerate() {
        let (line, meta) = each.ok()?;
        if !meta.usable {
            continue;
        }
        budget.charge_bytes(line.len()).ok()?;
        let number = u32::try_from(index + 1).ok()?;
        let in_span = span.is_none_or(|s| s.contains(&number));
        if in_span && span.is_some() {
            let lower = line.to_ascii_lowercase();
            let words = words_of(&lower);
            if let Some(at) = duration_at(&words)
                && !measured(&words, at)
            {
                if durations.len() < MAX_DURATIONS {
                    durations.push(number);
                } else {
                    more_durations = true;
                }
            }
        }
        let Some(part) = region(line) else {
            continue;
        };
        let ids = own_ids(part)?;
        if ids.is_empty() {
            continue;
        }
        if items.len() >= MAX_ITEMS {
            return None;
        }
        let deps = if in_span && span.is_some() { deps_of(line, &ids)? } else { Vec::new() };
        items.push(Item {
            line: number,
            in_span,
            state: state_of(line, number, &markers),
            condition: condition(line),
            deps,
            ids,
        });
    }
    Some(Scanned { items, durations, more_durations })
}

fn find<'a>(id: &str, items: &'a [Item]) -> Vec<&'a Item> {
    items.iter().filter(|item| item.ids.iter().any(|known| known == id)).collect()
}

/// The plan's own document answers first; otherwise every candidate document is consulted and a
/// definition counts only when it is the sole one, or when the candidates were not all read.
fn resolve<'a>(id: &str, plan: &'a Plan, extra: &'a [(String, Vec<Item>)], capped: bool) -> Found<'a> {
    match find(id, &plan.items).as_slice() {
        [item] => return Found::Def(&plan.doc, item),
        [] => {}
        _ => return Found::Ambiguous,
    }
    let all: Vec<(&str, &Item)> = extra
        .iter()
        .flat_map(|(path, items)| find(id, items).into_iter().map(move |item| (path.as_str(), item)))
        .collect();
    match (all.as_slice(), capped) {
        ([_, _, ..], _) => Found::Ambiguous,
        (_, true) => Found::NotEstablished,
        ([(path, item)], false) => Found::Def(path, item),
        ([], false) => Found::Missing,
    }
}

fn doc_digest(text: &str) -> String {
    framed_digest(b"plan-document/1", &[text.as_bytes()]).to_string()
}

fn plan_bounded(root: &Path, returned: &[Observation], budget: &ScanBudget<'_>) -> Option<Plan> {
    let mut reader = Evidence::open(root, budget.token(), DOC_READS).ok()?;
    let doc = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc).cloned().collect();
    let text = reader.load(&doc).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let span = generated::observed_lines(&text, &observed)?;
    let Scanned { items, durations, more_durations } = scan(&text, Some(&span), budget)?;

    let dependents: Vec<&Item> = items.iter().filter(|i| i.in_span && !i.deps.is_empty()).collect();
    if dependents.is_empty() || dependents.len() > MAX_DEPENDENTS {
        return None;
    }
    let screened = dependents.iter().flat_map(|i| i.ids.iter().chain(i.deps.iter().map(|d| &d.id)));
    if secret_marker(&doc) || screened.into_iter().any(|id| secret_marker(id)) {
        return None;
    }
    let mut unresolved: Vec<String> = Vec::new();
    for dep in dependents.iter().flat_map(|i| &i.deps) {
        budget.token().checkpoint().ok()?;
        if find(&dep.id, &items).is_empty() && !unresolved.contains(&dep.id) {
            unresolved.push(dep.id.clone());
        }
    }
    Some(Plan { doc, digest: doc_digest(&text), items, durations, more_durations, unresolved })
}

/// The prose documents of one search reply, without the plan itself. `None` when a path is
/// credential-shaped, because a document left out could hold a contradicting definition.
fn docs_of(reply: &Value, doc: &str) -> Option<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    for item in reply.get("results").and_then(Value::as_array).into_iter().flatten().take(SEARCH_LIMIT) {
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        if path == doc || !is_prose(path) || !safe_path(path) {
            continue;
        }
        if secret_marker(path) {
            return None;
        }
        if !found.iter().any(|p| p == path) {
            found.push(path.to_owned());
        }
    }
    Some(found)
}

/// The documents to read after the searches (at most `MAX_DOCS`, in order) and the identifiers
/// whose candidates do not all fit.
fn read_set(candidates: &Candidates, searched: &[String]) -> (Vec<String>, BTreeSet<String>) {
    let mut paths: Vec<String> = Vec::new();
    for id in searched {
        for path in candidates.docs.get(id).into_iter().flatten() {
            if paths.len() < MAX_DOCS && !paths.contains(path) {
                paths.push(path.clone());
            }
        }
    }
    let capped = searched
        .iter()
        .filter(|id| candidates.docs.get(*id).into_iter().flatten().any(|path| !paths.contains(path)))
        .cloned()
        .collect();
    (paths, capped)
}

/// Reopen the plan and every candidate document after the searches, then render and verify.
fn finish_bounded(
    root: &Path,
    style: Style,
    plan: &Plan,
    candidates: &Candidates,
    searched: &[String],
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let mut reader = Evidence::open(root, budget.token(), FETCH_READS).ok()?;
    let text = reader.load(&plan.doc).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    if doc_digest(&text) != plan.digest {
        return None;
    }
    let (paths, capped) = read_set(candidates, searched);
    let mut extra: Vec<(String, Vec<Item>)> = Vec::new();
    for path in &paths {
        let body = reader.load(path).ok()??;
        budget.charge_bytes(body.len()).ok()?;
        extra.push((path.clone(), scan(&body, None, budget)?.items));
    }

    let cite_style = if style.wiki { CitationStyle::Wiki } else { CitationStyle::Code };
    let at = |path: &str, line: u32| {
        render_citation(path, Some(LineAnchor { first: u64::from(line), through: None, outside: false }), cite_style)
    };
    let dependents: Vec<&Item> = plan.items.iter().filter(|i| i.in_span && !i.deps.is_empty()).collect();
    let mut out = FactText::new(style.max_bytes);
    out.literal("Plan prerequisites in ")?;
    out.push(&render_citation(&plan.doc, None, CitationStyle::Code)?)?;
    if style.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal("; dependent items: ")?;
    out.push(&render_token(TokenKind::Value, &dependents.len().to_string())?)?;
    out.literal("; documents consulted: ")?;
    out.push(&render_token(TokenKind::Value, &extra.len().to_string())?)?;
    out.literal(".")?;
    let mut findings = plan.durations.len();
    for item in &dependents {
        budget.token().checkpoint().ok()?;
        out.literal("\n- ")?;
        for (index, id) in item.ids.iter().enumerate() {
            if index > 0 {
                out.literal(" \u{b7} ")?;
            }
            push_id(&mut out, id)?;
        }
        out.literal(" ")?;
        out.push(&at(&plan.doc, item.line)?)?;
        out.literal("; status ")?;
        out.literal(item.state.word())?;
        for dep in &item.deps {
            let id = dep.id.as_str();
            let head = |out: &mut FactText, words: &'static str| -> Option<()> {
                out.literal("\n  prerequisite ")?;
                push_id(out, id)?;
                out.literal(words)?;
                out.literal(dep.cue)
            };
            match resolve(&dep.id, plan, &extra, capped.contains(&dep.id)) {
                Found::Def(path, def) => {
                    let place = at(path, def.line)?;
                    if def.state == State::Done {
                        head(&mut out, " is marked complete (cue ")?;
                    } else {
                        findings += 1;
                        head(&mut out, " is not marked complete (cue ")?;
                    }
                    out.literal(match def.state {
                        State::Done => "; ",
                        State::Open => "; status open at ",
                        State::Unmarked => "; no status marker at ",
                    })?;
                    out.push(&place)?;
                    out.literal(")")?;
                    if !def.condition {
                        findings += 1;
                        out.literal("\n  no observable completion condition stated for ")?;
                        push_id(&mut out, id)?;
                        out.literal(" ")?;
                        out.push(&place)?;
                    }
                }
                Found::Ambiguous => {
                    findings += 1;
                    head(&mut out, " is not marked complete (cue ")?;
                    out.literal("; defined more than once)")?;
                }
                Found::NotEstablished => {
                    findings += 1;
                    head(&mut out, " is not marked complete (cue ")?;
                    out.literal("; not established: more matching documents than the read limit)")?;
                }
                Found::Missing => {
                    findings += 1;
                    head(&mut out, " is not marked complete (cue ")?;
                    out.literal(if plan.unresolved.contains(&dep.id) && !searched.contains(&dep.id) {
                        "; not searched: search limit)"
                    } else {
                        "; no definition found in the read or returned documents)"
                    })?;
                }
            }
        }
    }
    if findings == 0 {
        return None;
    }
    for line in &plan.durations {
        out.literal("\nduration stated without comparable evidence: an estimate (")?;
        out.push(&at(&plan.doc, *line)?)?;
        out.literal(")")?;
    }
    if plan.more_durations {
        out.literal("\nmore durations are stated than listed (limit)")?;
    }
    out.literal("\nThe document's own order is kept; Bearing does not reorder the plan or estimate a duration.")?;
    out.literal("\nA completion condition is detected only as a verification cue beside a path or backticked name.")?;
    out.finish(reader.verify_cited(root)?)
}

#[cfg(test)]
fn plan(root: &Path, returned: &[Observation], cancel: &std::sync::atomic::AtomicBool) -> Option<Plan> {
    let budget = ScanBudget::new(super::budget::StopToken::new(cancel, None), SCAN);
    plan_bounded(root, returned, &budget)
}

#[cfg(test)]
fn finish(
    root: &Path,
    style: Style,
    plan: &Plan,
    candidates: &Candidates,
    searched: &[String],
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<VerifiedFact> {
    let budget = ScanBudget::new(super::budget::StopToken::new(cancel, None), SCAN);
    finish_bounded(root, style, plan, candidates, searched, &budget)
}

/// Whether this event may start a plan: the switch and a prose read.
fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_plan_prerequisites && returned.iter().any(|o| is_prose(&o.path) && safe_path(&o.path))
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
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, returned) {
            return None;
        }
        hooks
            .sessions
            .task_slot(cx.key, TaskKind::PlanCheck, root)
            .filter(|slot| *slot.payload == TaskPayload::PlanCheck)?
            .id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, Duration::from_millis(100)) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let observed = returned.to_vec();
    let Ok(Some(plan)) = job
        .blocking(SCAN, {
            let root_path = root_path.clone();
            move |budget| plan_bounded(&root_path, &observed, budget)
        })
        .await
    else {
        return nothing();
    };
    let searched: Vec<String> = plan.unresolved.iter().take(MAX_SEARCHES).cloned().collect();
    let mut candidates = Candidates::default();
    for id in &searched {
        // A failed search cannot support "no definition found".
        let Ok(Some(Some(reply))) = job.search(Box::pin(proposals::find(cx, index, id, "text", SEARCH_LIMIT, cutoff))).await else {
            return nothing();
        };
        let Some(docs) = docs_of(&reply, &plan.doc) else {
            return nothing();
        };
        candidates.docs.insert(id.clone(), docs);
    }
    let style = Style { wiki: cx.wording.wiki, prefix: cx.wording.prefix, max_bytes: cx.wording.max_bytes };
    let Ok(Some(fact)) = job
        .blocking(SCAN, {
            let searched = searched.clone();
            move |budget| finish_bounded(&root_path, style, &plan, &candidates, &searched, budget)
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"plan-prerequisites/2",
        &[index.as_bytes(), fact.root().as_os_str().as_encoded_bytes(), fact.text().as_bytes()],
    );
    let id = format!("plan:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::PlanCheck, root).is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;

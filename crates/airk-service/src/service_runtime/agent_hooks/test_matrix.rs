// SPDX-License-Identifier: Apache-2.0
//! N30, decision A44: which stated combinations existing tests are named for, before a check is added.
//!
//! After an explicit `design_test_matrix` request and a completed read of a Markdown document, the
//! returned, hash-verified lines must hold exactly one table whose header names at least two
//! dimensions from a closed list (`platform`, `OS`, `runtime`, `version`, `mode`, `profile`,
//! `backend`, `database` and similar). Each table row is a stated configuration, so only the value
//! pairs that a row states are combinations; nothing is crossed. At most six distinct values are
//! searched in the index; each search must be complete. The Rust test files it returns are read
//! through the rooted evidence reader. A test counts for a value only when its function name
//! contains the value's words; a test under any `cfg` or `ignore` attribute, or a file with a
//! non-test `cfg`, refuses the whole fact, and comments and strings are never parsed as code.
//!
//! Output names the closed dimension labels, guarded values and citations: for each combination,
//! the tests named for both values, or that no inspected test is named for both. Test names show
//! intent, not what a test exercises, and no oracle is ever named.

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits, valid_relative_path},
    generated,
    proposals::find,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token},
};
use airk_core::agent_assist::{
    FileRole,
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::{FindReply, Outcome},
};
use airk_core::identity::framed_digest;
use std::collections::BTreeSet;
use std::path::Path;
use tokio::time::Instant;

const MAX_SPAN_LINES: usize = 400;
const MAX_LINE_BYTES: usize = 4096;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_ROWS: usize = 24;
const MAX_VALUES: usize = 6;
const MAX_COLUMNS: usize = 8;
const MAX_VALUE_CHARS: usize = 40;
const MAX_FILES: usize = 8;
const MAX_TESTS: usize = 400;
const MAX_LISTED: usize = 8;
const MAX_SITES: usize = 3;
const SEARCH_LIMIT: usize = 20;
/// Closed dimension headers and how each is shown.
const DIMENSIONS: [(&str, &str); 18] = [
    ("platform", "platform"),
    ("os", "OS"),
    ("operating system", "operating system"),
    ("runtime", "runtime"),
    ("version", "version"),
    ("mode", "mode"),
    ("profile", "profile"),
    ("backend", "backend"),
    ("database", "database"),
    ("store", "store"),
    ("transport", "transport"),
    ("browser", "browser"),
    ("arch", "arch"),
    ("architecture", "architecture"),
    ("configuration", "configuration"),
    ("deployment", "deployment"),
    ("edition", "edition"),
    ("tier", "tier"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Combination {
    row: u32,
    first: (&'static str, String),
    second: (&'static str, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Table {
    first: u32,
    last: u32,
    combinations: Vec<Combination>,
    values: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Test {
    path: String,
    line: u32,
    name: String,
}

// ---------------------------------------------------------------------------------------------
// The table.

fn fence_marker(line: &str) -> Option<(char, usize, bool)> {
    let line = line.trim_start();
    let marker = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|c| *c == marker).count();
    (length >= 3).then(|| (marker, length, line[length..].trim().is_empty()))
}

/// Lines inside or on a code fence; a closer must match the opener's marker and length.
fn fenced(lines: &[&str]) -> Vec<bool> {
    let mut open: Option<(char, usize)> = None;
    lines
        .iter()
        .map(|raw| match (open, fence_marker(raw)) {
            (None, Some((marker, length, _))) => {
                open = Some((marker, length));
                true
            }
            (Some((marker, length)), Some((m, l, bare))) if m == marker && l >= length && bare => {
                open = None;
                true
            }
            (Some(_), _) => true,
            (None, None) => false,
        })
        .collect()
}

/// Lines a reader does not see as a table: fenced, inside an HTML comment, or indented code
/// (four spaces or a tab).
fn hidden(lines: &[&str]) -> Vec<bool> {
    let fences = fenced(lines);
    let mut comment = false;
    lines
        .iter()
        .zip(fences)
        .map(|(raw, fence)| {
            let was = comment;
            if !fence {
                let mut rest = *raw;
                loop {
                    if comment {
                        let Some((_, after)) = rest.split_once("-->") else { break };
                        comment = false;
                        rest = after;
                    } else {
                        let Some((_, after)) = rest.split_once("<!--") else { break };
                        comment = true;
                        rest = after;
                    }
                }
            }
            fence || was || comment || raw.contains("<!--") || raw.starts_with("    ") || raw.starts_with('\t')
        })
        .collect()
}

/// The cells of a table row: exactly one leading and one trailing pipe are removed, so an empty
/// cell keeps its column. `None` when the row is not delimited by pipes.
fn cells(row: &str) -> Option<Vec<String>> {
    let inner = row.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(
        inner
            .split('|')
            .map(|cell| cell.trim().trim_matches(['`', '*']).trim().to_owned())
            .collect(),
    )
}

/// A separator row with exactly `width` cells of dashes and optional alignment colons.
fn separator(line: &str, width: usize) -> bool {
    cells(line).is_some_and(|cells| {
        cells.len() == width
            && cells.iter().all(|cell| {
                let core = cell.trim_start_matches(':').trim_end_matches(':');
                !core.is_empty() && core.chars().all(|c| c == '-')
            })
    })
}

fn dimension(header: &str) -> Option<&'static str> {
    let lower = header.to_ascii_lowercase();
    DIMENSIONS.iter().find(|(key, _)| *key == lower).map(|(_, shown)| *shown)
}

/// The single dimension table of the returned lines; `None` when there is none, more than one,
/// or any of its values is not a bounded single token.
fn table(text: &str, numbers: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<Table> {
    let lines: Vec<&str> = text.split('\n').collect();
    if numbers.len() > MAX_SPAN_LINES
        || numbers.iter().any(|n| lines.get(*n as usize - 1).is_none_or(|l| l.len() > MAX_LINE_BYTES))
    {
        return None;
    }
    let hidden = hidden(&lines);
    let seen = |n: u32| numbers.contains(&n) && !hidden[n as usize - 1];
    let mut found: Option<Table> = None;
    for number in budget.iter(numbers) {
        let number = *number.ok()?;
        budget.charge_bytes(lines[number as usize - 1].len()).ok()?;
        let header = lines[number as usize - 1];
        if !seen(number) || !seen(number + 1) {
            continue;
        }
        let Some(heads) = cells(header) else { continue };
        if !separator(lines[number as usize], heads.len()) {
            continue;
        }
        let dims: Vec<(usize, &'static str)> =
            heads.iter().enumerate().filter_map(|(at, h)| dimension(h).map(|d| (at, d))).collect();
        if dims.len() < 2 {
            continue;
        }
        // A repeated dimension, or more columns than the pair bound allows, states no matrix.
        let distinct: BTreeSet<&str> = dims.iter().map(|(_, name)| *name).collect();
        if distinct.len() != dims.len() || heads.len() > MAX_COLUMNS {
            return None;
        }
        if found.is_some() {
            // Two dimension tables in the lines read: which one applies is not established.
            return None;
        }
        let mut combinations = Vec::new();
        let mut values: Vec<String> = Vec::new();
        let mut row = number + 2;
        let mut last = number + 1;
        while seen(row) && lines[row as usize - 1].trim_start().starts_with('|') {
            let cells = cells(lines[row as usize - 1]).filter(|cells| cells.len() == heads.len())?;
            let mut stated: Vec<(&'static str, String)> = Vec::new();
            for &(at, name) in &dims {
                let value = cells.get(at)?;
                if value.is_empty()
                    || value.chars().count() > MAX_VALUE_CHARS
                    || render_token(TokenKind::Value, value).is_none()
                {
                    return None;
                }
                if !values.contains(value) {
                    values.push(value.clone());
                    if values.len() > MAX_VALUES {
                        return None;
                    }
                }
                stated.push((name, value.clone()));
            }
            for i in 0..stated.len() {
                for j in i + 1..stated.len() {
                    budget.charge_matches(1).ok()?;
                    let combination = Combination { row, first: stated[i].clone(), second: stated[j].clone() };
                    if !combinations.iter().any(|c: &Combination| c.first == combination.first && c.second == combination.second) {
                        combinations.push(combination);
                    }
                }
            }
            last = row;
            row += 1;
            if (row - number - 2) as usize > MAX_ROWS {
                return None;
            }
        }
        if combinations.is_empty() || values.len() > MAX_VALUES {
            return None;
        }
        found = Some(Table { first: number, last, combinations, values });
    }
    found
}

// ---------------------------------------------------------------------------------------------
// Rust tests.

/// The source with comments, string and character literals blanked; newlines are kept.
fn code_only(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let blank = |out: &mut String, ch: char| out.push(if ch == '\n' { '\n' } else { ' ' });
    let mut at = 0;
    while at < c.len() {
        let next = c.get(at + 1).copied();
        if c[at] == '/' && next == Some('/') {
            while at < c.len() && c[at] != '\n' {
                blank(&mut out, c[at]);
                at += 1;
            }
            continue;
        }
        if c[at] == '/' && next == Some('*') {
            let mut depth = 0;
            while at < c.len() {
                if c[at] == '/' && c.get(at + 1) == Some(&'*') {
                    depth += 1;
                    blank(&mut out, c[at]);
                    blank(&mut out, '*');
                    at += 2;
                    continue;
                }
                if c[at] == '*' && c.get(at + 1) == Some(&'/') {
                    depth -= 1;
                    blank(&mut out, c[at]);
                    blank(&mut out, '/');
                    at += 2;
                    if depth == 0 {
                        break;
                    }
                    continue;
                }
                blank(&mut out, c[at]);
                at += 1;
            }
            continue;
        }
        // `r"…"`, `br"…"` and `cr"…"`, with any number of hashes.
        let r_at = if matches!(c[at], 'b' | 'c') && next == Some('r') { at + 1 } else { at };
        if c[r_at] == 'r'
            && matches!(c.get(r_at + 1), Some('"' | '#'))
            && !c.get(at.wrapping_sub(1)).is_some_and(|p| p.is_alphanumeric() || *p == '_')
        {
            let hashes = c[r_at + 1..].iter().take_while(|ch| **ch == '#').count();
            if c.get(r_at + 1 + hashes) == Some(&'"') {
                let close: Vec<char> = std::iter::once('"').chain(std::iter::repeat_n('#', hashes)).collect();
                let mut end = r_at + 2 + hashes;
                while end < c.len() && !c[end..].starts_with(&close) {
                    end += 1;
                }
                for ch in &c[at..(end + close.len()).min(c.len())] {
                    blank(&mut out, *ch);
                }
                at = end + close.len();
                continue;
            }
        }
        if c[at] == '"' {
            blank(&mut out, '"');
            at += 1;
            while at < c.len() && c[at] != '"' {
                if c[at] == '\\' {
                    blank(&mut out, c[at]);
                    at += 1;
                }
                if at < c.len() {
                    blank(&mut out, c[at]);
                    at += 1;
                }
            }
            if at < c.len() {
                blank(&mut out, '"');
                at += 1;
            }
            continue;
        }
        if c[at] == '\'' {
            // A character literal: 'x', '\n', '\u{..}'. A lifetime has no closing quote nearby.
            let close = if next == Some('\\') {
                c[at + 2..].iter().take(10).position(|ch| *ch == '\'').map(|p| at + 2 + p)
            } else {
                (c.get(at + 2) == Some(&'\'')).then_some(at + 2)
            };
            if let Some(end) = close {
                for ch in &c[at..=end] {
                    blank(&mut out, *ch);
                }
                at = end + 1;
                continue;
            }
        }
        out.push(c[at]);
        at += 1;
    }
    out
}

/// The `#[test]` functions of one Rust file, with their lines. `None` when the file carries any
/// `cfg` other than `cfg(test)`, or a test carries `cfg` or `ignore`: whether those run is not
/// established, so nothing is claimed for the file.
fn rust_tests(path: &str, text: &str, budget: &ScanBudget<'_>) -> Option<Vec<Test>> {
    let code = code_only(text);
    // A `macro_rules!` template can carry test-shaped items that are never expanded.
    if code
        .match_indices("macro_rules")
        .any(|(at, _)| !code[..at].ends_with(|ch: char| ch.is_alphanumeric() || ch == '_'))
    {
        return None;
    }
    let mut tests = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut line: u32 = 1;
    let c: Vec<char> = code.chars().collect();
    let mut at = 0;
    budget.charge_bytes(text.len()).ok()?;
    while at < c.len() {
        if at % 4096 == 0 {
            budget.token().checkpoint().ok()?;
        }
        match c[at] {
            '\n' => {
                line += 1;
                at += 1;
            }
            '#' if c.get(at + 1) == Some(&'[') || (c.get(at + 1) == Some(&'!') && c.get(at + 2) == Some(&'[')) => {
                let start = c[at..].iter().position(|ch| *ch == '[')? + at + 1;
                let mut depth = 1;
                let mut end = start;
                while end < c.len() && depth > 0 {
                    match c[end] {
                        '[' => depth += 1,
                        ']' => depth -= 1,
                        '\n' => line += 1,
                        _ => {}
                    }
                    end += 1;
                }
                if depth > 0 {
                    return None;
                }
                let attr: String = c[start..end.saturating_sub(1)].iter().filter(|ch| !ch.is_whitespace()).collect();
                if attr.starts_with("cfg") && attr != "cfg(test)" {
                    return None;
                }
                pending.push(attr);
                at = end;
            }
            ';' | '{' | '}' => {
                pending.clear();
                at += 1;
            }
            'f' if c.get(at + 1) == Some(&'n')
                && c.get(at + 2).is_some_and(|ch| ch.is_whitespace())
                && !at.checked_sub(1).is_some_and(|p| c[p].is_alphanumeric() || c[p] == '_') =>
            {
                let name: String = c[at + 2..]
                    .iter()
                    .skip_while(|ch| ch.is_whitespace())
                    .take_while(|ch| ch.is_alphanumeric() || **ch == '_')
                    .collect();
                let is_test = pending
                    .iter()
                    .any(|a| a == "test" || a.ends_with("::test") || a.contains("::test("));
                if is_test {
                    if pending.iter().any(|a| a.starts_with("ignore") || a.starts_with("cfg")) {
                        return None;
                    }
                    if !name.is_empty() && name.chars().count() <= 160 {
                        tests.push(Test { path: path.to_owned(), line, name });
                    }
                    if tests.len() > MAX_TESTS {
                        return None;
                    }
                }
                pending.clear();
                at += 2;
            }
            _ => at += 1,
        }
    }
    Some(tests)
}

fn words_of(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether a test name contains the value's words, in order and adjacent.
fn names(test: &str, value: &str) -> bool {
    let name = words_of(test);
    let wanted = words_of(value);
    !wanted.is_empty() && name.windows(wanted.len()).any(|w| w == wanted.as_slice())
}

// ---------------------------------------------------------------------------------------------
// Rendering.

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

fn render(doc: &str, table: &Table, tests: &[Test], files: usize, searches: usize, style: Style) -> Option<FactText> {
    let cite_style = if style.wiki { CitationStyle::Wiki } else { CitationStyle::Code };
    let anchor = |first: u32, through: Option<u32>| {
        Some(LineAnchor { first: u64::from(first), through: through.map(u64::from), outside: false })
    };
    let number = |text: &mut FactText, n: usize| text.push(&render_token(TokenKind::Value, &n.to_string())?);
    let mut text = FactText::new(style.max_bytes);
    text.literal("QA matrix evidence for the table at ")?;
    text.push(&render_citation(doc, anchor(table.first, Some(table.last)), cite_style)?)?;
    if style.prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
    text.literal(": ")?;
    number(&mut text, table.combinations.len())?;
    text.literal(" stated combinations, from ")?;
    number(&mut text, files)?;
    text.literal(" Rust test files found by ")?;
    number(&mut text, searches)?;
    text.literal(" complete index searches.")?;
    for combination in table.combinations.iter().take(MAX_LISTED) {
        text.literal("\n- ")?;
        for (n, (name, value)) in [&combination.first, &combination.second].into_iter().enumerate() {
            if n > 0 {
                text.literal(" \u{d7} ")?;
            }
            text.literal(name)?;
            text.literal(" `")?;
            text.push(&render_token(TokenKind::Value, value)?)?;
            text.literal("`")?;
        }
        text.literal(" (")?;
        text.push(&render_citation(doc, anchor(combination.row, None), cite_style)?)?;
        text.literal("): ")?;
        let sites: Vec<&Test> = tests
            .iter()
            .filter(|t| names(&t.name, &combination.first.1) && names(&t.name, &combination.second.1))
            .collect();
        if sites.is_empty() {
            text.literal("no inspected test is named for both")?;
            continue;
        }
        text.literal("tests named for both at ")?;
        for (n, site) in sites.iter().take(MAX_SITES).enumerate() {
            if n > 0 {
                text.literal(", ")?;
            }
            text.push(&render_citation(&site.path, anchor(site.line, None), cite_style)?)?;
        }
        if sites.len() > MAX_SITES {
            text.literal(", and ")?;
            number(&mut text, sites.len() - MAX_SITES)?;
            text.literal(" more")?;
        }
    }
    let more = table.combinations.len().saturating_sub(MAX_LISTED);
    if more > 0 {
        text.literal("\n")?;
        number(&mut text, more)?;
        text.literal(" further combinations not listed.")?;
    }
    text.literal("\nTest names show intent, not what a test exercises; no oracle is inferred.")?;
    Some(text)
}

// ---------------------------------------------------------------------------------------------
// Resolution and delivery.

fn read_table(root: &Path, doc: &str, observed: &[Observation], budget: &ScanBudget<'_>) -> Option<Table> {
    let mut evidence = Evidence::open(
        root,
        budget.token(),
        ReadLimits { files: 1, file_bytes: MAX_FILE_BYTES, total_bytes: MAX_FILE_BYTES },
    )
    .ok()?;
    let text = evidence.load(doc).ok()??;
    let spanned: Vec<Observation> = observed.iter().filter(|o| o.path == doc).cloned().collect();
    let numbers = generated::observed_lines(&text, &spanned)?;
    table(&text, &numbers, budget)
}

/// The Rust test files of complete index searches; `None` on any failed, partial or capped search.
fn test_files(replies: &[serde_json::Value], cap: usize) -> Option<Vec<String>> {
    let mut paths: Vec<String> = Vec::new();
    for value in replies {
        let reply: FindReply = serde_json::from_value(value.clone()).ok()?;
        if reply.outcome == Outcome::NotIndexed
            || reply.dropped != 0
            || reply.limit_reached.is_some()
            || reply.total != reply.results.len()
            || reply.results.len() >= cap
        {
            return None;
        }
        for result in &reply.results {
            if result.role == FileRole::Test
                && result.path.ends_with(".rs")
                && valid_relative_path(&result.path)
                && !paths.contains(&result.path)
            {
                paths.push(result.path.clone());
            }
        }
    }
    (paths.len() <= MAX_FILES).then_some(paths)
}

#[allow(clippy::too_many_arguments)]
fn prepare(
    root: &Path,
    doc: &str,
    observed: &[Observation],
    expected: &Table,
    paths: &[String],
    searches: usize,
    style: Style,
    budget: &ScanBudget<'_>,
) -> Option<Option<VerifiedFact>> {
    let mut evidence = Evidence::open(
        root,
        budget.token(),
        ReadLimits {
            files: 1 + MAX_FILES,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: (1 + MAX_FILES as u64) * MAX_FILE_BYTES,
        },
    )
    .ok()?;
    let text = evidence.load(doc).ok()??;
    let spanned: Vec<Observation> = observed.iter().filter(|o| o.path == doc).cloned().collect();
    let numbers = generated::observed_lines(&text, &spanned)?;
    if table(&text, &numbers, budget).as_ref() != Some(expected) {
        return None;
    }
    let mut tests = Vec::new();
    for path in budget.iter(paths) {
        let path = path.ok()?;
        // An unreadable or vanished test file refuses the whole fact.
        let source = evidence.load(path).ok()??;
        tests.extend(rust_tests(path, &source, budget)?);
        if tests.len() > MAX_TESTS {
            return None;
        }
    }
    let Some(fact) = render(doc, expected, &tests, paths.len(), searches, style) else {
        return Some(None);
    };
    let verified = evidence.verify_cited(root)?;
    Some(fact.finish(verified))
}

/// Whether this event may start: the switch, an open request and a ranged Markdown read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_test_matrix && requested && doc_of(returned).is_some()
}

fn doc_of(returned: &[Observation]) -> Option<&str> {
    returned
        .iter()
        .find(|o| {
            let lower = o.path.to_ascii_lowercase();
            (lower.ends_with(".md") || lower.ends_with(".markdown"))
                && valid_relative_path(&o.path)
                && o.first_line.is_some()
                && o.last_line.is_some()
                && !o.line_sha256.is_empty()
        })
        .map(|o| o.path.as_str())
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
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::TestMatrix, root)?;
        if slot.payload != &TaskPayload::TestMatrix || !admitted(cx.s, true, returned) {
            return None;
        }
        slot.id
    };
    let doc = doc_of(returned)?.to_owned();
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, std::time::Duration::from_millis(100)) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let limits = ScanLimits { matches: MAX_SPAN_LINES + MAX_FILES, bytes: (1 + MAX_FILES) * MAX_FILE_BYTES as usize };
    let (root_path, observed, path) = (Path::new(root).to_owned(), returned.to_vec(), doc.clone());
    let Ok(Some(table)) = job.blocking(limits, move |budget| read_table(&root_path, &path, &observed, budget)).await else {
        return nothing();
    };
    let mut replies = Vec::new();
    for value in &table.values {
        let Ok(Some(Some(reply))) = job.search(Box::pin(find(cx, index, value, "text", SEARCH_LIMIT, cutoff))).await else {
            return nothing();
        };
        replies.push(reply);
    }
    let cap = SEARCH_LIMIT.min(usize::try_from(cx.s.find_text_hits).unwrap_or(SEARCH_LIMIT));
    let Some(paths) = test_files(&replies, cap) else {
        return nothing();
    };
    let style = Style { wiki: cx.wording.wiki, prefix: cx.wording.prefix, max_bytes: cx.wording.max_bytes };
    let searches = replies.len();
    let (root_path, observed) = (Path::new(root).to_owned(), returned.to_vec());
    let Ok(Some(Some(fact))) = job
        .blocking(limits, move |budget| {
            prepare(&root_path, &doc, &observed, &table, &paths, searches, style, budget)
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"test-matrix/1",
        &[index.as_bytes(), fact.root().as_os_str().as_encoded_bytes(), fact.text().as_bytes()],
    );
    let id = format!("test-matrix:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::TestMatrix, root).is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late { HookReply::nothing(HookReason::NothingToAdd) } else { reply }))
}

#[cfg(test)]
mod tests;

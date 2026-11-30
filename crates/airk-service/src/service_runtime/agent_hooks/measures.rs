// SPDX-License-Identifier: Apache-2.0
//! Bearing N25 (decision A52). After an explicit benchmark question whose prompt names each
//! compared pair as a backticked row with two values and units, and a completed read of the
//! Markdown that records them, locate each value in exactly one table cell of that row whose
//! number and unit both match, inside the hash-verified returned lines. Conditions come only from
//! the matched cell's column header and row, the table's own section and the enclosing section's
//! opening lines: unit, denominator, period, revision, runtime, toolchain, hardware and cache state.
//! Each pair says which conditions are stated and equal, which differ, which are not established
//! as the same and which are unstated, with the arithmetic difference. Unstated cache state is
//! never the same. No cause is attributed, no row label or prose is rendered, and anything
//! ambiguous delivers nothing.

#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token},
};
use airk_core::agent_assist::{
    hook::Observation,
    secret_marker,
    session::{MeasurePair, MeasureScope, TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tokio::time::Instant;

/// Returned Markdown files searched for the compared values.
const MAX_READ_PATHS: usize = 4;
const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024;
/// Lines of one document considered; a longer document is over the bound.
const MAX_LINES: usize = 8_000;
/// Table rows and matched cells charged to one resolution.
const MAX_WORK: usize = 16_384;
/// Words of a hardware label.
const MAX_HARDWARE_WORDS: usize = 6;
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

fn markdown_path(path: &str) -> bool {
    (path.ends_with(".md") || path.ends_with(".markdown"))
        && path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !secret_marker(path)
}

fn eligible(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_measure_denominators && returned.iter().any(|item| markdown_path(&item.path))
}

/// One condition value and the line it was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    text: String,
    line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Denominator {
    Call,
    Operation,
    Request,
    Iteration,
    Message,
    Second,
}

impl Denominator {
    fn text(self) -> &'static str {
        match self {
            Self::Call => "per call",
            Self::Operation => "per operation",
            Self::Request => "per request",
            Self::Iteration => "per iteration",
            Self::Message => "per message",
            Self::Second => "per second",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cache {
    Steady,
    Warm,
    Cold,
}

impl Cache {
    fn text(self) -> &'static str {
        match self {
            Self::Steady => "steady state",
            Self::Warm => "warm",
            Self::Cold => "cold",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Conditions {
    denominator: Option<(Denominator, u32)>,
    period: Option<Token>,
    revision: Option<Token>,
    /// The `.NET` runtime version, exactly as written.
    runtime: Option<Token>,
    /// `BenchmarkDotNet` and `.NET SDK` versions, exactly as written.
    toolchain: BTreeMap<&'static str, Token>,
    hardware: Option<Token>,
    cache: Option<(Cache, u32)>,
}

/// One located value.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Located {
    path: String,
    line: u32,
    column: usize,
    conditions: Conditions,
}

#[derive(Debug, PartialEq, Eq)]
struct PairResult {
    pair: MeasurePair,
    located: Option<[Located; 2]>,
}

fn unit_code(word: &str) -> Option<&'static str> {
    Some(match word.trim_matches(|c: char| "*_,.;:()".contains(c)) {
        "us" | "\u{b5}s" | "\u{3bc}s" | "microsecond" | "microseconds" => "us",
        "ms" | "millisecond" | "milliseconds" => "ms",
        "ns" | "nanosecond" | "nanoseconds" => "ns",
        "s" | "sec" | "second" | "seconds" => "s",
        "%" => "pct",
        "B" | "bytes" => "b",
        _ => return None,
    })
}

/// A number with an optional unit code, as written in a table cell.
fn cell_number(cell: &str) -> Option<(String, Option<&'static str>)> {
    let cell = cell.trim().trim_matches('*').trim();
    let end = cell
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(cell.len());
    let (number, rest) = cell.split_at(end);
    if number.is_empty() || !number.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let number = number.replace(',', "");
    let rest = rest.trim();
    if rest.is_empty() {
        return Some((number, None));
    }
    Some((number, Some(unit_code(rest)?)))
}

fn same_number(a: &str, b: &str) -> bool {
    matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

fn split_row(line: &str) -> Vec<&str> {
    let inner = line.trim().trim_start_matches('|');
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(str::trim).collect()
}

fn separator(line: &str) -> bool {
    let cells = split_row(line);
    !cells.is_empty()
        && cells
            .iter()
            .all(|c| !c.is_empty() && c.bytes().all(|b| b"-: ".contains(&b)) && c.contains('-'))
}

fn fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("```") || line.starts_with("~~~")
}

/// A Markdown table: its header line and row lines.
struct Table {
    header: u32,
    rows: Vec<u32>,
}

/// Headings outside fences (line, level) and tables anywhere, by 1-based line.
/// A document's headings (line, level) and tables.
type Outline = (Vec<(u32, usize)>, Vec<Table>);

fn outline(lines: &[&str], budget: &ScanBudget<'_>) -> Option<Outline> {
    let (mut headings, mut tables) = (Vec::new(), Vec::new());
    let mut fenced = false;
    let mut i = 0;
    while i < lines.len() {
        budget.charge_matches(1).ok()?;
        let line = lines[i];
        if fence(line) {
            fenced = !fenced;
            i += 1;
            continue;
        }
        if !fenced && line.starts_with('#') {
            let level = line.bytes().take_while(|&b| b == b'#').count();
            if line.as_bytes().get(level) == Some(&b' ') {
                headings.push((i as u32 + 1, level));
            }
        }
        if line.trim_start().starts_with('|') && lines.get(i + 1).is_some_and(|n| separator(n)) {
            let mut rows = Vec::new();
            let mut j = i + 2;
            while j < lines.len() && lines[j].trim_start().starts_with('|') {
                budget.charge_matches(1).ok()?;
                rows.push(j as u32 + 1);
                j += 1;
            }
            tables.push(Table {
                header: i as u32 + 1,
                rows,
            });
            i = j;
            continue;
        }
        i += 1;
    }
    Some((headings, tables))
}

/// Numbers and dotted versions inside a label, such as `8` and `6.0.1` in `.NET 8 6.0.1`.
fn numbers(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|t| t.trim_matches('.'))
        .filter(|t| !t.is_empty() && t.starts_with(|c: char| c.is_ascii_digit()))
        .collect()
}

/// The words of a line without Markdown emphasis.
fn words(line: &str) -> Vec<String> {
    line.replace(['*', '`'], "")
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",;:()[]".contains(c)).to_owned())
        .filter(|w| !w.is_empty())
        .collect()
}

fn version(word: &str) -> bool {
    let word = word.trim_start_matches('v').trim_end_matches('.');
    let parts: Vec<&str> = word.split('.').collect();
    (parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
        || (parts.len() == 2
            && parts[1] == "x"
            && !parts[0].is_empty()
            && parts[0].bytes().all(|b| b.is_ascii_digit()))
}

/// `<unit> per X` (with `unit_required`) or `per X`: the denominator class.
fn denominator(line: &str, unit_required: bool) -> Option<Denominator> {
    let words = words(&line.to_ascii_lowercase());
    let at = words.iter().position(|w| w == "per")?;
    if unit_required
        && at
            .checked_sub(1)
            .and_then(|i| unit_code(&words[i]))
            .is_none()
    {
        return None;
    }
    Some(match words.get(at + 1)?.trim_end_matches('.') {
        "call" | "calls" | "invocation" => Denominator::Call,
        "operation" | "op" | "ops" => Denominator::Operation,
        "request" | "requests" => Denominator::Request,
        "iteration" => Denominator::Iteration,
        "message" => Denominator::Message,
        "second" => Denominator::Second,
        _ => return None,
    })
}

/// The unit a `<unit> per X` phrase states.
fn phrase_unit(line: &str) -> Option<&'static str> {
    let words = words(&line.to_ascii_lowercase());
    let at = words.iter().position(|w| w == "per")?;
    unit_code(&words[at.checked_sub(1)?])
}

fn period(line: &str) -> Option<String> {
    let words = words(line);
    for (i, word) in words.iter().enumerate() {
        if MONTHS.contains(&word.to_ascii_lowercase().as_str())
            && let Some(year) = words.get(i + 1)
            && year.len() == 4
            && year.bytes().all(|b| b.is_ascii_digit())
        {
            return Some(format!("{word} {year}"));
        }
        let iso: Vec<&str> = word.split('-').collect();
        if iso.len() == 3
            && iso[0].len() == 4
            && iso[1].len() == 2
            && iso[2].len() == 2
            && iso.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(word.clone());
        }
    }
    line.to_ascii_lowercase()
        .contains("same day")
        .then(|| "same day".to_owned())
}

/// The version after `.NET` (not `.NET SDK`), exactly as written.
fn runtime(text: &str) -> Option<String> {
    let words = words(text);
    words.windows(2).find_map(|pair| {
        (pair[0] == ".NET"
            && pair[1].starts_with(|c: char| c.is_ascii_digit())
            && pair[1].bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        .then(|| pair[1].clone())
    })
}

fn toolchain(line: &str) -> Vec<(&'static str, String)> {
    let words = words(line);
    let mut found = Vec::new();
    for (i, word) in words.iter().enumerate() {
        if word == "BenchmarkDotNet"
            && let Some(v) = words.get(i + 1).filter(|v| version(v))
        {
            found.push((
                "BenchmarkDotNet",
                v.trim_start_matches('v').trim_end_matches('.').to_owned(),
            ));
        }
        if word == ".NET"
            && words.get(i + 1).is_some_and(|w| w == "SDK")
            && let Some(v) = words.get(i + 2).filter(|v| version(v))
        {
            found.push((".NET SDK", v.trim_end_matches('.').to_owned()));
        }
    }
    found
}

fn hardware(line: &str) -> Option<String> {
    let words = words(line);
    let start = words.iter().position(|w| {
        matches!(
            w.as_str(),
            "AMD" | "Intel" | "Apple" | "Ampere" | "Qualcomm"
        )
    })?;
    let mut taken = Vec::new();
    for word in words.iter().skip(start).take(MAX_HARDWARE_WORDS) {
        let word = word.trim_end_matches('.');
        taken.push(word);
        if word.bytes().any(|b| b.is_ascii_digit()) {
            let text = taken.join(" ");
            return text
                .split(' ')
                .all(|word| render_token(TokenKind::Value, word).is_some())
                .then_some(text);
        }
    }
    None
}

fn cache(line: &str) -> Option<Cache> {
    let lower = line.to_ascii_lowercase().replace('-', " ");
    let lower = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    [
        ("steady state", Cache::Steady),
        ("cold start", Cache::Cold),
        ("first run", Cache::Cold),
        ("uncached", Cache::Cold),
        ("cold", Cache::Cold),
        ("warm", Cache::Warm),
        ("cached", Cache::Warm),
    ]
    .iter()
    .find(|(cue, _)| lower.contains(cue))
    .map(|(_, class)| *class)
}

/// The table's own heading, the lines between it and the table, and the enclosing section's
/// opening lines (before its first subsection, never the title's).
struct Scope {
    heading: Option<u32>,
    own: Vec<u32>,
    parent: Vec<u32>,
}

fn scope_of(headings: &[(u32, usize)], table: &Table) -> Scope {
    let own = headings
        .iter()
        .rev()
        .find(|(line, _)| *line < table.header)
        .copied();
    let mut scope = Scope {
        heading: own.map(|(line, _)| line),
        own: own.map_or_else(Vec::new, |(line, _)| {
            (line + 1..table.header).rev().collect()
        }),
        parent: Vec::new(),
    };
    if let Some((own_line, own_level)) = own
        && let Some(&(parent, level)) = headings
            .iter()
            .rev()
            .find(|(line, level)| *line < own_line && *level < own_level)
        && level >= 2
    {
        let next = headings
            .iter()
            .find(|(line, _)| *line > parent)
            .map_or(own_line, |(line, _)| *line);
        scope.parent = (parent..next).rev().collect();
    }
    scope
}

/// The table's unit when a cell carries none: the column header, the table's heading or own
/// lines, then a `<unit> per X` phrase in the enclosing section's opening lines.
fn table_unit(lines: &[&str], scope: &Scope, header: &str) -> Option<&'static str> {
    let at = |line: u32| lines[(line - 1) as usize];
    phrase_unit(header)
        .or_else(|| scope.heading.and_then(|h| phrase_unit(at(h))))
        .or_else(|| scope.own.iter().find_map(|&l| phrase_unit(at(l))))
        .or_else(|| scope.parent.iter().find_map(|&l| phrase_unit(at(l))))
}

fn conditions(
    lines: &[&str],
    scope: &Scope,
    table: &Table,
    row_line: u32,
    header: &str,
) -> Conditions {
    let at = |line: u32| lines[(line - 1) as usize];
    let prose = |line: u32| !at(line).trim_start().starts_with('|');
    let own: Vec<u32> = scope
        .heading
        .into_iter()
        .chain(scope.own.iter().copied())
        .filter(|&l| prose(l))
        .collect();
    let parent: Vec<u32> = scope.parent.iter().copied().filter(|&l| prose(l)).collect();
    // Denominator: the column, the table's own section, then a stated `<unit> per X` intro line.
    let stated = denominator(header, false)
        .map(|d| (d, table.header))
        .or_else(|| {
            own.iter()
                .find_map(|&l| denominator(at(l), false).map(|d| (d, l)))
        })
        .or_else(|| {
            (header == "Mean" && own.iter().any(|&l| at(l).contains("BenchmarkDotNet")))
                .then_some((Denominator::Call, table.header))
        })
        .or_else(|| {
            parent
                .iter()
                .find_map(|&l| denominator(at(l), true).map(|d| (d, l)))
        });
    let mut found = Conditions {
        denominator: stated,
        ..Conditions::default()
    };
    let first = |find: &dyn Fn(&str) -> Option<String>| {
        own.iter()
            .chain(parent.iter())
            .find_map(|&l| find(at(l)).map(|text| Token { text, line: l }))
    };
    found.period = first(&|text| period(text));
    found.revision = numbers(header)
        .into_iter()
        .find(|n| version(n))
        .map(|v| Token {
            text: v.to_owned(),
            line: table.header,
        })
        .or_else(|| {
            scope.heading.and_then(|h| {
                words(at(h))
                    .into_iter()
                    .find(|w| version(w))
                    .map(|v| Token {
                        text: v.trim_end_matches('.').to_owned(),
                        line: h,
                    })
            })
        });
    found.runtime = runtime(header)
        .map(|text| Token {
            text,
            line: table.header,
        })
        .or_else(|| {
            runtime(at(row_line)).map(|text| Token {
                text,
                line: row_line,
            })
        });
    for &l in own.iter().chain(parent.iter()) {
        for (tool, ver) in toolchain(at(l)) {
            found
                .toolchain
                .entry(tool)
                .or_insert(Token { text: ver, line: l });
        }
    }
    found.hardware = first(&|text| hardware(text));
    found.cache = own
        .iter()
        .chain(parent.iter())
        .find_map(|&l| cache(at(l)).map(|c| (c, l)));
    found
}

struct Document {
    path: String,
    text: String,
    observed: BTreeSet<u32>,
}

/// The single cell of `row` holding `number` in `unit`.
fn locate(
    documents: &[Document],
    outlines: &[Outline],
    terms: &BTreeSet<&str>,
    row: &str,
    number: &str,
    unit: &str,
    budget: &ScanBudget<'_>,
) -> Option<Located> {
    // (document, table, row line, column, score)
    let mut candidates: Vec<(usize, usize, u32, usize, usize)> = Vec::new();
    for (d, document) in documents.iter().enumerate() {
        let lines: Vec<&str> = document.text.split('\n').collect();
        let (headings, tables) = &outlines[d];
        for (t, table) in tables.iter().enumerate() {
            let header_cells = split_row(lines[(table.header - 1) as usize]);
            let scope = scope_of(headings, table);
            for entry in budget.iter(&table.rows) {
                let row_line = *entry.ok()?;
                let cells = split_row(lines[(row_line - 1) as usize]);
                if !cells.contains(&row) {
                    continue;
                }
                for (c, cell) in cells.iter().enumerate() {
                    let Some((value, cell_unit)) = cell_number(cell) else {
                        continue;
                    };
                    if !same_number(&value, number) {
                        continue;
                    }
                    budget.charge_matches(1).ok()?;
                    let header = header_cells.get(c).copied().unwrap_or("");
                    let stated = cell_unit.or_else(|| table_unit(&lines, &scope, header));
                    if stated != Some(unit) {
                        continue;
                    }
                    let score = numbers(header)
                        .iter()
                        .filter(|n| terms.contains(*n))
                        .count();
                    candidates.push((d, t, row_line, c, score));
                }
            }
        }
    }
    let best = candidates.iter().map(|c| c.4).max()?;
    candidates.retain(|c| c.4 == best);
    let [(d, t, row_line, column, _)] = candidates[..] else {
        return None;
    };
    let document = &documents[d];
    if !document.observed.contains(&row_line) {
        return None;
    }
    let lines: Vec<&str> = document.text.split('\n').collect();
    let (headings, tables) = &outlines[d];
    let table = &tables[t];
    let header_cells = split_row(lines[(table.header - 1) as usize]);
    let header = header_cells.get(column).copied().unwrap_or("");
    let conditions = conditions(&lines, &scope_of(headings, table), table, row_line, header);
    Some(Located {
        path: document.path.clone(),
        line: row_line,
        column: column + 1,
        conditions,
    })
}

fn read_limits() -> ReadLimits {
    ReadLimits {
        files: MAX_READ_PATHS,
        file_bytes: MAX_FILE_BYTES,
        total_bytes: MAX_TOTAL_BYTES,
    }
}

/// Load the returned Markdown files and locate every pair.
fn resolve(
    evidence: &mut Evidence<'_>,
    scope: &MeasureScope,
    returned: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<Vec<PairResult>> {
    let mut observations: BTreeMap<&str, Vec<Observation>> = BTreeMap::new();
    for item in returned.iter().filter(|item| markdown_path(&item.path)) {
        observations
            .entry(&item.path)
            .or_default()
            .push(item.clone());
        if observations.len() > MAX_READ_PATHS {
            return None;
        }
    }
    let mut documents = Vec::new();
    for entry in budget.iter(observations) {
        let (path, observed) = entry.ok()?;
        let text = evidence.load(path).ok()??;
        budget.charge_bytes(text.len()).ok()?;
        if text.split('\n').count() > MAX_LINES {
            return None;
        }
        let observed = generated::observed_lines(&text, &observed)?;
        documents.push(Document {
            path: path.to_owned(),
            text,
            observed,
        });
    }
    let outlines = documents
        .iter()
        .map(|d| outline(&d.text.split('\n').collect::<Vec<_>>(), budget))
        .collect::<Option<Vec<_>>>()?;
    let terms: BTreeSet<&str> = scope.terms.iter().map(String::as_str).collect();
    let mut results = Vec::new();
    for pair in &scope.pairs {
        let mut located = Vec::new();
        // Both values of a pair must be in the same unit.
        if pair.values[0].1 != pair.values[1].1 {
            results.push(PairResult {
                pair: pair.clone(),
                located: None,
            });
            continue;
        }
        for (number, unit) in &pair.values {
            if let Some(found) = locate(
                &documents, &outlines, &terms, &pair.row, number, unit, budget,
            ) {
                located.push(found);
            }
        }
        budget.token().checkpoint().ok()?;
        results.push(PairResult {
            pair: pair.clone(),
            located: <[Located; 2]>::try_from(located).ok(),
        });
    }
    Some(results)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Same,
    Differs,
    NotEstablished,
    Unstated,
}

struct Renderer {
    text: FactText,
    wiki: bool,
}

impl Renderer {
    fn literal(&mut self, text: &'static str) -> Option<()> {
        self.text.literal(text)
    }

    fn value(&mut self, value: &str) -> Option<()> {
        self.text.push(&render_token(TokenKind::Value, value)?)
    }

    /// Space-separated words, each a guarded value (a hardware model or a month and year).
    fn prose(&mut self, value: &str) -> Option<()> {
        for (i, word) in value.split(' ').enumerate() {
            if i > 0 {
                self.literal(" ")?;
            }
            self.value(word)?;
        }
        Some(())
    }

    fn number(&mut self, value: u64) -> Option<()> {
        self.value(&value.to_string())
    }

    fn cite(&mut self, path: &str, line: u32) -> Option<()> {
        let style = if self.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        };
        self.text.push(&render_citation(
            path,
            Some(LineAnchor {
                first: u64::from(line),
                through: None,
                outside: false,
            }),
            style,
        )?)
    }

    fn line(&mut self, line: u32) -> Option<()> {
        self.literal(" (line ")?;
        self.number(u64::from(line))?;
        self.literal(")")
    }
}

fn unit_text(code: &str) -> &'static str {
    match code {
        "ns" => "ns",
        "us" => "us",
        "ms" => "ms",
        "s" => "s",
        "pct" => "%",
        "b" => "B",
        "kb" => "KB",
        _ => "MB",
    }
}

fn decimal(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// One condition's verdict and its rendering into `out`.
type Piece = Box<dyn Fn(&mut Renderer) -> Option<()>>;

fn condition_rows(x: &Conditions, y: &Conditions) -> Vec<(Verdict, Piece)> {
    let mut rows: Vec<(Verdict, Piece)> = Vec::new();
    // Denominator.
    match (x.denominator, y.denominator) {
        (Some((a, _)), Some((b, _))) if a == b => {
            rows.push((
                Verdict::Same,
                Box::new(move |r| {
                    r.literal("denominator ")?;
                    r.literal(a.text())
                }),
            ));
        }
        (Some((a, la)), Some((b, lb))) => rows.push((
            Verdict::Differs,
            Box::new(move |r| {
                r.literal("denominator ")?;
                r.literal(a.text())?;
                r.line(la)?;
                r.literal(" / ")?;
                r.literal(b.text())?;
                r.line(lb)
            }),
        )),
        _ => rows.push((Verdict::Unstated, Box::new(|r| r.literal("denominator")))),
    }
    // Period: "same day" matches only its own line.
    match (x.period.clone(), y.period.clone()) {
        (Some(a), Some(b)) if a.text == b.text && (a.text != "same day" || a.line == b.line) => {
            rows.push((
                Verdict::Same,
                Box::new(move |r| {
                    r.literal("period ")?;
                    r.prose(&a.text)
                }),
            ));
        }
        (Some(a), Some(b)) => rows.push((
            Verdict::Differs,
            Box::new(move |r| {
                r.literal("period ")?;
                r.prose(&a.text)?;
                r.line(a.line)?;
                r.literal(" / ")?;
                r.prose(&b.text)?;
                r.line(b.line)
            }),
        )),
        _ => rows.push((Verdict::Unstated, Box::new(|r| r.literal("period")))),
    }
    // Revision, runtime and hardware are exact strings.
    for (name, second, a, b, differs) in [
        (
            "revision ",
            "",
            x.revision.clone(),
            y.revision.clone(),
            Verdict::Differs,
        ),
        (
            "runtime .NET ",
            ".NET ",
            x.runtime.clone(),
            y.runtime.clone(),
            Verdict::NotEstablished,
        ),
        (
            "hardware ",
            "",
            x.hardware.clone(),
            y.hardware.clone(),
            Verdict::NotEstablished,
        ),
    ] {
        let prose = name == "hardware ";
        match (a, b) {
            (Some(a), Some(b)) if a.text == b.text => rows.push((
                Verdict::Same,
                Box::new(move |r| {
                    r.literal(name)?;
                    if prose {
                        r.prose(&a.text)
                    } else {
                        r.value(&a.text)
                    }
                }),
            )),
            (Some(a), Some(b)) => rows.push((
                differs,
                Box::new(move |r| {
                    r.literal(name)?;
                    if prose {
                        r.prose(&a.text)?
                    } else {
                        r.value(&a.text)?
                    }
                    r.line(a.line)?;
                    r.literal(" / ")?;
                    r.literal(second)?;
                    if prose {
                        r.prose(&b.text)?
                    } else {
                        r.value(&b.text)?
                    }
                    r.line(b.line)
                }),
            )),
            _ => rows.push((
                Verdict::Unstated,
                Box::new(move |r| r.literal(name.trim_end())),
            )),
        }
    }
    // Toolchain: the same tools with exactly the same versions.
    let tools = |c: &Conditions| -> Vec<(&'static str, String)> {
        c.toolchain
            .iter()
            .map(|(k, v)| (*k, v.text.clone()))
            .collect()
    };
    let (ta, tb) = (tools(x), tools(y));
    let render_tools = |list: Vec<(&'static str, String)>| -> Piece {
        Box::new(move |r| {
            for (i, (tool, ver)) in list.iter().enumerate() {
                if i > 0 {
                    r.literal(", ")?;
                }
                r.literal(tool)?;
                r.literal(" ")?;
                r.value(ver)?;
            }
            Some(())
        })
    };
    if ta.is_empty() || tb.is_empty() {
        rows.push((Verdict::Unstated, Box::new(|r| r.literal("toolchain"))));
    } else if ta == tb {
        let shown = render_tools(ta);
        rows.push((
            Verdict::Same,
            Box::new(move |r| {
                r.literal("toolchain ")?;
                shown(r)
            }),
        ));
    } else {
        let (a, b) = (render_tools(ta), render_tools(tb));
        rows.push((
            Verdict::Differs,
            Box::new(move |r| {
                r.literal("toolchain ")?;
                a(r)?;
                r.literal(" / ")?;
                b(r)
            }),
        ));
    }
    // Cache state is the same only when both sides state the same class.
    match (x.cache, y.cache) {
        (Some((a, _)), Some((b, _))) if a == b => rows.push((
            Verdict::Same,
            Box::new(move |r| {
                r.literal("cache state ")?;
                r.literal(a.text())
            }),
        )),
        (Some((a, la)), Some((b, lb))) => rows.push((
            Verdict::Differs,
            Box::new(move |r| {
                r.literal("cache state ")?;
                r.literal(a.text())?;
                r.line(la)?;
                r.literal(" / ")?;
                r.literal(b.text())?;
                r.line(lb)
            }),
        )),
        _ => rows.push((
            Verdict::Unstated,
            Box::new(|r| r.literal("cache state; a warm or cold comparison cannot be established")),
        )),
    }
    rows
}

fn render_pair(
    r: &mut Renderer,
    index: usize,
    result: &PairResult,
    located: &[Located; 2],
) -> Option<()> {
    let [a, b] = located;
    let [(na, ua), (nb, _)] = &result.pair.values;
    r.literal("Pair ")?;
    r.number(index as u64 + 1)?;
    r.literal(": ")?;
    r.value(na)?;
    r.literal(" ")?;
    r.literal(unit_text(ua))?;
    r.literal(" at ")?;
    r.cite(&a.path, a.line)?;
    r.literal(" (column ")?;
    r.number(a.column as u64)?;
    r.literal(") and ")?;
    r.value(nb)?;
    r.literal(" ")?;
    r.literal(unit_text(ua))?;
    r.literal(" at ")?;
    r.cite(&b.path, b.line)?;
    r.literal(" (column ")?;
    r.number(b.column as u64)?;
    r.literal(")")?;
    if let (Ok(from), Ok(to)) = (na.parse::<f64>(), nb.parse::<f64>()) {
        let delta = to - from;
        let sign = if delta >= 0.0 { "+" } else { "" };
        r.literal("; difference ")?;
        r.value(&format!("{sign}{}", decimal(delta)))?;
        r.literal(" ")?;
        r.literal(unit_text(ua))?;
        if from != 0.0 {
            r.literal(" (")?;
            r.value(&format!("{sign}{}%", decimal(delta / from * 100.0)))?;
            r.literal(")")?;
        }
    }
    r.literal(".\n  Same: unit ")?;
    r.literal(unit_text(ua))?;
    let rows = condition_rows(&a.conditions, &b.conditions);
    for (verdict, title) in [
        (Verdict::Same, ""),
        (Verdict::Differs, "\n  Differs: "),
        (Verdict::NotEstablished, "\n  Not established as the same: "),
        (Verdict::Unstated, "\n  Not stated on both sides: "),
    ] {
        let mut first = verdict != Verdict::Same;
        for (_, piece) in rows.iter().filter(|(v, _)| *v == verdict) {
            if first {
                r.literal(title)?;
                first = false;
            } else {
                r.literal("; ")?;
            }
            piece(r)?;
        }
        if !first || verdict == Verdict::Same {
            r.literal(".")?;
        }
    }
    // Revision is what a comparison usually varies; everything else must be stated and equal.
    let matched = rows
        .iter()
        .enumerate()
        .all(|(i, (v, _))| *v == Verdict::Same || (i == 2 && *v == Verdict::Differs));
    if matched {
        r.literal("\n  The stated conditions match apart from the revision; the document does not state a cause.\n")
    } else {
        r.literal("\n  These conditions differ or are not established, so the difference does not establish a regression or an improvement.\n")
    }
}

fn render(results: &[PairResult], limit: usize, wiki: bool, shown: usize) -> Option<FactText> {
    let mut r = Renderer {
        text: FactText::new(limit),
        wiki,
    };
    r.literal("Benchmark comparison (completed read)\n")?;
    let mut count = 0;
    let mut omitted = 0;
    for (index, result) in results.iter().enumerate() {
        match &result.located {
            Some(located) if count < shown => {
                render_pair(&mut r, index, result, located)?;
                count += 1;
            }
            Some(_) => omitted += 1,
            None => {
                r.literal("Pair ")?;
                r.number(index as u64 + 1)?;
                r.literal(" was not found in exactly one table cell of the named row with that number and unit.\n")?;
            }
        }
    }
    if count == 0 {
        return None;
    }
    if omitted > 0 {
        r.number(omitted)?;
        r.literal(" more pair(s) not shown.\n")?;
    }
    r.literal("Conditions are read only from each cell's column and row, its table's section and the enclosing section's opening lines; no cause is attributed.")?;
    Some(r.text)
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    if !eligible(cx.s, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (scope, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::MeasureComparison, root)?;
        let TaskPayload::MeasureComparison(scope) = slot.payload else {
            return None;
        };
        (scope.clone(), slot.id)
    };
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let (root_path, returned, wording) =
        (Path::new(root).to_owned(), returned.to_vec(), cx.wording);
    let Ok(Some(fact)) = job
        .blocking(
            ScanLimits {
                matches: MAX_WORK,
                bytes: MAX_TOTAL_BYTES as usize,
            },
            move |budget| {
                let mut evidence =
                    Evidence::open(&root_path, budget.token(), read_limits()).ok()?;
                let results = resolve(&mut evidence, &scope, &returned, budget)?;
                let pairs = results.iter().filter(|r| r.located.is_some()).count();
                // The largest number of pairs that fits the addition bound.
                let text = (1..=pairs)
                    .rev()
                    .find_map(|shown| render(&results, wording.max_bytes, wording.wiki, shown))?;
                text.finish(evidence.verify_cited(&root_path)?)
            },
        )
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"measure-denominators/2",
        &[
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("measures:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::MeasureComparison, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

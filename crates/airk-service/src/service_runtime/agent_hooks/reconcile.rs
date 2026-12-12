// SPDX-License-Identifier: Apache-2.0
//! N40, decision A38: reconcile two reported numbers before explaining their difference.
//!
//! After an explicit `reconcile_reports` request, a completed read of a Markdown or SVG source is
//! held for the turn as its exact returned lines. A second such read in the same turn is compared
//! with it. Only percent and ratio figures are claims; a signed figure, a clause with both
//! directions, or a figure in a code fence is refused. Two claims pair only when they have the
//! same unit and direction, every subject word of the narrower claim prefix-matches the other, and
//! each side is the other's only compatible claim (a range may gather several values). Each bound
//! is quantized once, from its exact decimal value, at the coarser precision of that bound pair.
//!
//! A pair is rounding only when its bounds agree and both sides state the same qualifiers. When the
//! values agree but the stated scope differs, or when they differ, both values and qualifiers are
//! cited. No cause is ever given, and output is built only from guarded tokens and citations.

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    proposals::secret,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::agent_assist::{
    hook::{Observation, line_sha256},
    session::{HeldReport, TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::Path;
use tokio::time::Instant;

const MAX_CLAIMS: usize = 64;
const MAX_SPAN_LINES: usize = 400;
const MAX_LINE_BYTES: usize = 4096;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_PAIRS: usize = 6;
const MAX_VALUES: usize = 8;
const MAX_QUALIFIERS: usize = 4;
const MAX_SUBJECTS: usize = 12;
const MAX_DECIMALS: u32 = 6;
/// How many chart text nodes back a value may take its label from.
const LABEL_REACH: usize = 3;
const QUALIFIER_CUES: [&str; 10] = [
    "all",
    "only",
    "across",
    "of",
    "on",
    "excluding",
    "including",
    "except",
    "without",
    "per",
];
const QUALIFIER_STOPS: [&str; 8] = ["and", "or", "but", "than", "with", "is", "are", "was"];
const UP: [&str; 9] = [
    "faster",
    "higher",
    "more",
    "increase",
    "increased",
    "up",
    "improvement",
    "improved",
    "gain",
];
const DOWN: [&str; 9] = [
    "slower",
    "lower",
    "less",
    "decrease",
    "decreased",
    "down",
    "reduction",
    "regression",
    "drop",
];
const STOP_WORDS: [&str; 44] = [
    "the",
    "and",
    "are",
    "was",
    "were",
    "than",
    "calls",
    "call",
    "per",
    "with",
    "from",
    "that",
    "this",
    "these",
    "those",
    "for",
    "its",
    "all",
    "only",
    "across",
    "each",
    "every",
    "about",
    "roughly",
    "approximately",
    "around",
    "nearly",
    "almost",
    "percent",
    "times",
    "over",
    "under",
    "into",
    "when",
    "what",
    "which",
    "shows",
    "says",
    "value",
    "values",
    "total",
    "number",
    "figure",
    "report",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Markdown,
    Svg,
}

fn format_of(path: &str) -> Option<Format> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        Some(Format::Markdown)
    } else if lower.ends_with(".svg") {
        Some(Format::Svg)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Percent,
    Ratio,
}

impl Unit {
    fn symbol(self) -> &'static str {
        match self {
            Self::Percent => "%",
            Self::Ratio => "\u{d7}",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
}

/// An exact decimal: `mantissa / 10^decimals`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bound {
    mantissa: i64,
    decimals: u32,
}

impl Bound {
    fn cmp_value(self, other: Self) -> Ordering {
        let scale = |b: Self, to: u32| i128::from(b.mantissa) * 10i128.pow(to - b.decimals);
        let to = self.decimals.max(other.decimals);
        scale(self, to).cmp(&scale(other, to))
    }

    /// Quantized once, half away from zero, at `decimals`.
    fn at(self, decimals: u32) -> i128 {
        let m = i128::from(self.mantissa);
        if decimals >= self.decimals {
            return m * 10i128.pow(decimals - self.decimals);
        }
        let f = 10i128.pow(self.decimals - decimals);
        let q = (m.abs() + f / 2) / f;
        if m < 0 { -q } else { q }
    }

    fn text(self) -> String {
        let digits = self.mantissa.unsigned_abs().to_string();
        if self.decimals == 0 {
            return digits;
        }
        let d = self.decimals as usize;
        let padded = format!("{digits:0>width$}", width = d + 1);
        let (int, frac) = padded.split_at(padded.len() - d);
        format!("{int}.{frac}")
    }

    /// Whether `self` and `other` agree at the coarser of their precisions, and at which.
    fn agrees(self, other: Self) -> Option<u32> {
        let d = self.decimals.min(other.decimals);
        (self.at(d) == other.at(d)).then_some(d)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Claim {
    line: u32,
    lo: Bound,
    hi: Bound,
    unit: Unit,
    direction: Option<Direction>,
    subjects: Vec<String>,
    qualifiers: Vec<(String, u32)>,
}

impl Claim {
    fn range(&self) -> bool {
        self.lo != self.hi
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Source {
    path: String,
    claims: Vec<Claim>,
    /// Chart captions: qualifiers stated for every claim of the source.
    document: Vec<(String, u32)>,
}

#[derive(Debug, PartialEq)]
enum Extracted {
    Claims(Source),
    /// More claims, a longer line or more lines than the bounds allow.
    Over,
}

// ---------------------------------------------------------------------------------------------
// Figures.

/// A decimal at `start`: digits, optional thousands groups and up to six decimals. A version such
/// as `6.0.1` is not a number.
fn parse_number(c: &[char], start: usize) -> Option<(Bound, usize)> {
    let mut at = start;
    let mut mantissa: i64 = 0;
    let mut digits = 0;
    let push = |mantissa: i64, d: char| {
        mantissa
            .checked_mul(10)?
            .checked_add(i64::from(d.to_digit(10)?))
    };
    while at < c.len() && c[at].is_ascii_digit() {
        mantissa = push(mantissa, c[at])?;
        digits += 1;
        at += 1;
    }
    if digits == 0 || digits > 12 {
        return None;
    }
    while c.get(at) == Some(&',')
        && (1..=3).all(|k| c.get(at + k).is_some_and(char::is_ascii_digit))
        && !c.get(at + 4).is_some_and(char::is_ascii_digit)
    {
        for k in 1..=3 {
            mantissa = push(mantissa, c[at + k])?;
        }
        at += 4;
    }
    let mut decimals = 0;
    if c.get(at) == Some(&'.') && c.get(at + 1).is_some_and(char::is_ascii_digit) {
        at += 1;
        while at < c.len() && c[at].is_ascii_digit() {
            mantissa = push(mantissa, c[at])?;
            decimals += 1;
            at += 1;
        }
        if decimals > MAX_DECIMALS
            || (c.get(at) == Some(&'.') && c.get(at + 1).is_some_and(char::is_ascii_digit))
        {
            return None;
        }
    }
    Some((Bound { mantissa, decimals }, at))
}

fn word_at(c: &[char], at: usize) -> String {
    c[at.min(c.len())..]
        .iter()
        .take_while(|ch| ch.is_alphabetic())
        .collect()
}

fn unit_at(c: &[char], at: usize) -> Option<(Unit, usize)> {
    match c.get(at) {
        Some('%') => return Some((Unit::Percent, at + 1)),
        Some('\u{d7}') => return Some((Unit::Ratio, at + 1)),
        Some('x') if !c.get(at + 1).is_some_and(|n| n.is_alphanumeric()) => {
            return Some((Unit::Ratio, at + 1));
        }
        _ => {}
    }
    let from = if c.get(at) == Some(&' ') { at + 1 } else { at };
    let word = word_at(c, from);
    let end = from + word.chars().count();
    let unit = match word.as_str() {
        "percent" => Unit::Percent,
        "times" => Unit::Ratio,
        _ => return None,
    };
    (!c.get(end).is_some_and(|n| n.is_alphanumeric())).then_some((unit, end))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Figure {
    lo: Bound,
    hi: Bound,
    unit: Unit,
}

/// The percent and ratio figures of `text`. A signed figure (`+12%`, `-12%`) is refused, and a
/// range must be ascending with one unit. `None` when there are more than `cap`.
fn figures(text: &str, cap: usize) -> Option<Vec<Figure>> {
    let c: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < c.len() {
        if !c[at].is_ascii_digit() {
            at += 1;
            continue;
        }
        let before = at.checked_sub(1).map(|p| c[p]);
        let glued = before
            .is_some_and(|p| p.is_alphanumeric() || matches!(p, '.' | '_' | '#' | '/' | '@' | ','));
        let signed = before.is_some_and(|p| matches!(p, '+' | '-' | '\u{2212}'));
        let skip = |mut from: usize| {
            while from < c.len() && (c[from].is_alphanumeric() || matches!(c[from], '.' | ',')) {
                from += 1;
            }
            from
        };
        let Some((first, end)) = parse_number(&c, at).filter(|_| !glued) else {
            at = skip(at + 1);
            continue;
        };
        let mut unit = unit_at(&c, end);
        let mut next = unit.map_or(end, |u| u.1);
        let mut hi = first;
        let dash = c
            .get(next)
            .is_some_and(|d| matches!(d, '\u{2013}' | '\u{2014}' | '-'));
        let mut broken = false;
        if dash
            && c.get(next + 1).is_some_and(char::is_ascii_digit)
            && let Some((second, end2)) = parse_number(&c, next + 1)
        {
            let own = unit_at(&c, end2);
            match (unit, own) {
                (Some(a), Some(b)) if a.0 != b.0 => broken = true,
                _ => {
                    if second.cmp_value(first) != Ordering::Greater {
                        broken = true;
                    }
                    hi = second;
                    next = own.map_or(end2, |u| u.1);
                    unit = own.or(unit);
                }
            }
        }
        if let Some((unit, _)) = unit
            && !signed
            && !broken
            && !c.get(next).is_some_and(|n| n.is_ascii_digit() || *n == '.')
        {
            found.push(Figure {
                lo: first,
                hi,
                unit,
            });
            if found.len() > cap {
                return None;
            }
        }
        at = next.max(at + 1);
    }
    Some(found)
}

// ---------------------------------------------------------------------------------------------
// Words.

fn credential_like(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    secret(text)
        || ["sk-", "ghp_", "gho_", "github_pat_", "akia", "xox", "eyj"]
            .iter()
            .any(|marker| lower.contains(marker))
        || text
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word.len() >= 16 && word.bytes().any(|b| b.is_ascii_digit()))
}

fn lower_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The direction a clause states; `Err` when it states both.
fn direction(text: &str) -> Result<Option<Direction>, ()> {
    let words = lower_words(text);
    let up = words.iter().any(|w| UP.contains(&w.as_str()));
    let down = words.iter().any(|w| DOWN.contains(&w.as_str()));
    match (up, down) {
        (true, true) => Err(()),
        (true, false) => Ok(Some(Direction::Up)),
        (false, true) => Ok(Some(Direction::Down)),
        (false, false) => Ok(None),
    }
}

fn subjects(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in lower_words(text) {
        if word.chars().count() >= 3
            && word.chars().any(char::is_alphabetic)
            && !STOP_WORDS.contains(&word.as_str())
            && !UP.contains(&word.as_str())
            && !DOWN.contains(&word.as_str())
            && !credential_like(&word)
            && !found.contains(&word)
            && found.len() < MAX_SUBJECTS
        {
            found.push(word);
        }
    }
    found
}

/// Inclusion qualifiers in one clause: a closed cue and at most three following words. Only
/// phrases whose words each render as a guarded value are kept, so the compared scope is what is
/// shown: the closed cue as fixed text and every following word as its own value token.
fn qualifiers(text: &str, line: u32) -> Vec<(String, u32)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let bare = |w: &str| {
        w.trim_matches(|c: char| !c.is_alphanumeric() && c != '.')
            .trim_end_matches('.')
            .to_lowercase()
    };
    let mut found: Vec<(String, u32)> = Vec::new();
    let mut at = 0;
    while at < words.len() && found.len() < MAX_QUALIFIERS {
        let cue = bare(words[at]);
        if !QUALIFIER_CUES.contains(&cue.as_str()) || words[at].ends_with([',', ';', ':']) {
            at += 1;
            continue;
        }
        let reach = match cue.as_str() {
            "per" => 1,
            "of" => 2,
            _ => 3,
        };
        let mut phrase = vec![cue.clone()];
        let mut next = at + 1;
        while next < words.len() && phrase.len() <= reach {
            let raw = words[next];
            let word = raw.trim_end_matches(|c: char| ",;:)(!?\"'.".contains(c));
            let lower = bare(raw);
            if word.is_empty()
                || QUALIFIER_STOPS.contains(&lower.as_str())
                || QUALIFIER_CUES.contains(&lower.as_str())
            {
                break;
            }
            if cue == "of"
                && phrase.len() == 1
                && !word.chars().all(|c| c.is_ascii_digit() || c == ',')
            {
                break;
            }
            phrase.push(word.to_owned());
            next += 1;
            if raw.len() != word.len() {
                break;
            }
        }
        let text = phrase.join(" ");
        if phrase.len() > 1
            && !credential_like(&text)
            && phrase[1..]
                .iter()
                .all(|word| render_token(TokenKind::Value, word).is_some())
            && !found.iter().any(|(known, _)| *known == text)
        {
            found.push((text, line));
        }
        at = next.max(at + 1);
    }
    found
}

// ---------------------------------------------------------------------------------------------
// Sources.

/// A fence opener or closer: its marker character and length.
fn fence_marker(line: &str) -> Option<(char, usize, bool)> {
    let line = line.trim_start();
    let marker = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|c| *c == marker).count();
    (length >= 3).then(|| (marker, length, line[length..].trim().is_empty()))
}

/// Which lines lie inside or on a code fence. A closer must use the opener's marker, be at least
/// as long and carry no info string.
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

/// A Markdown line without emphasis, code marks, link targets or inline HTML.
fn plain_markdown(line: &str) -> String {
    let mut out = String::new();
    let c: Vec<char> = line.chars().collect();
    let mut at = 0;
    while at < c.len() {
        match c[at] {
            '*' | '`' => at += 1,
            '!' if c.get(at + 1) == Some(&'[') => at += 1,
            ']' if c.get(at + 1) == Some(&'(') => {
                while at < c.len() && c[at] != ')' {
                    at += 1;
                }
                at += 1;
            }
            '[' => at += 1,
            '<' => {
                while at < c.len() && c[at] != '>' {
                    at += 1;
                }
                at += 1;
            }
            ch => {
                out.push(ch);
                at += 1;
            }
        }
    }
    out
}

fn clauses(sentence: &str) -> Vec<&str> {
    let mut parts = vec![sentence];
    for cut in [";", ", ", " and ", " but ", " while ", " whereas "] {
        parts = parts.iter().flat_map(|part| part.split(cut)).collect();
    }
    parts
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect()
}

fn separator(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('|')
        && line.contains('-')
        && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn cells(row: &str) -> Vec<String> {
    plain_markdown(&row.replace("\\|", "/"))
        .trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

/// Claims and caption qualifiers collected under the claim bound.
struct Collector {
    claims: Vec<Claim>,
    document: Vec<(String, u32)>,
    over: bool,
}

impl Collector {
    fn new() -> Self {
        Self {
            claims: Vec::new(),
            document: Vec::new(),
            over: false,
        }
    }

    fn add(
        &mut self,
        line: u32,
        text: &str,
        subject: &[String],
        quals: Vec<(String, u32)>,
        dir: Option<Direction>,
    ) {
        let room = MAX_CLAIMS.saturating_sub(self.claims.len());
        let Some(found) = figures(text, room) else {
            self.over = true;
            return;
        };
        for figure in found {
            self.claims.push(Claim {
                line,
                lo: figure.lo,
                hi: figure.hi,
                unit: figure.unit,
                direction: dir,
                subjects: subject.to_vec(),
                qualifiers: quals.clone(),
            });
        }
    }

    fn caption(&mut self, text: &str, line: u32) {
        for qualifier in qualifiers(text, line) {
            if self.document.len() < MAX_QUALIFIERS
                && !self.document.iter().any(|(known, _)| *known == qualifier.0)
            {
                self.document.push(qualifier);
            }
        }
    }
}

fn markdown(lines: &[&str], numbers: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<Collector> {
    let fences = fenced(lines);
    let mut out = Collector::new();
    for number in budget.iter(numbers) {
        let number = *number.ok()?;
        let index = number as usize - 1;
        let raw = lines.get(index)?.trim_end_matches('\r');
        budget.charge_bytes(raw.len()).ok()?;
        if fences[index] || raw.trim_start().starts_with('#') {
            continue;
        }
        if raw.trim_start().starts_with('|') {
            if separator(raw) || lines.get(index + 1).is_some_and(|n| separator(n)) {
                continue;
            }
            // The column header counts only when its line was returned too.
            let header = (2..=index)
                .rev()
                .find(|&h| lines.get(h - 1).is_some_and(|l| separator(l)))
                .filter(|&h| numbers.contains(&(h as u32 - 1)) && numbers.contains(&(h as u32)))
                .map(|h| cells(lines[h - 2]));
            let row = cells(raw);
            let label = row.first().cloned().unwrap_or_default();
            let words: Vec<&String> = row
                .iter()
                .filter(|cell| figures(cell, 0).is_some_and(|f| f.is_empty()))
                .collect();
            let quals: Vec<(String, u32)> = words
                .iter()
                .flat_map(|cell| qualifiers(cell, number))
                .take(MAX_QUALIFIERS)
                .collect();
            for (column, cell) in row.iter().enumerate().skip(1) {
                let heading = header
                    .as_ref()
                    .and_then(|h| h.get(column))
                    .map_or("", String::as_str);
                let Ok(dir) = direction(&format!("{cell} {heading}")) else {
                    continue;
                };
                out.add(number, cell, &subjects(&label), quals.clone(), dir);
            }
        } else {
            let text = plain_markdown(raw).replace("? ", ". ").replace("! ", ". ");
            for sentence in text.split(". ") {
                for part in clauses(sentence) {
                    let Ok(dir) = direction(part) else { continue };
                    out.add(number, part, &subjects(part), qualifiers(part, number), dir);
                }
            }
        }
        if out.over {
            return Some(out);
        }
    }
    Some(out)
}

fn unescape(text: &str) -> String {
    text.replace("&times;", "\u{d7}")
        .replace("&#215;", "\u{d7}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// The contents of single-line `<tag ...>...</tag>` elements, inner markup removed.
fn elements(line: &str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        if !after.starts_with([' ', '>']) {
            rest = after;
            continue;
        }
        let Some(body) = after.find('>').map(|gt| &after[gt + 1..]) else {
            break;
        };
        let Some(end) = body.find(&close) else { break };
        found.push(unescape(&plain_markdown(&body[..end])));
        rest = &body[end + close.len()..];
    }
    found
}

fn attribute(line: &str, name: &str) -> Option<String> {
    let start = line.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = line[start..].find('"')?;
    Some(unescape(&line[start..start + end]))
}

fn svg(lines: &[&str], numbers: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<Collector> {
    let mut out = Collector::new();
    let mut label: Option<(Vec<String>, usize)> = None;
    for number in budget.iter(numbers) {
        let number = *number.ok()?;
        let raw = lines.get(number as usize - 1)?;
        budget.charge_bytes(raw.len()).ok()?;
        if raw.contains("<svg")
            && let Some(text) = attribute(raw, "aria-label")
        {
            out.caption(&text, number);
        }
        for tag in ["title", "desc"] {
            for text in elements(raw, tag) {
                out.caption(&text, number);
            }
        }
        for text in elements(raw, "text") {
            label = label.and_then(|(words, age)| (age < LABEL_REACH).then_some((words, age + 1)));
            let found = figures(&text, MAX_CLAIMS).map(|f| f.is_empty());
            if found == Some(true) {
                out.caption(&text, number);
                let words = subjects(&text);
                if !words.is_empty() {
                    label = Some((words, 0));
                }
                continue;
            }
            let Ok(dir) = direction(&text) else { continue };
            let mut words = subjects(&text);
            if let Some((near, _)) = &label {
                for word in near {
                    if !words.contains(word) && words.len() < MAX_SUBJECTS {
                        words.push(word.clone());
                    }
                }
            }
            out.add(number, &text, &words, qualifiers(&text, number), dir);
            if out.over {
                return Some(out);
            }
        }
    }
    Some(out)
}

fn extract(
    path: &str,
    text: &str,
    numbers: &BTreeSet<u32>,
    budget: &ScanBudget<'_>,
) -> Option<Extracted> {
    let lines: Vec<&str> = text.split('\n').collect();
    if numbers.len() > MAX_SPAN_LINES
        || numbers.iter().any(|n| {
            lines
                .get(*n as usize - 1)
                .is_none_or(|l| l.len() > MAX_LINE_BYTES)
        })
    {
        return Some(Extracted::Over);
    }
    let collected = match format_of(path)? {
        Format::Markdown => markdown(&lines, numbers, budget)?,
        Format::Svg => svg(&lines, numbers, budget)?,
    };
    if collected.over || collected.claims.len() > MAX_CLAIMS {
        return Some(Extracted::Over);
    }
    Some(Extracted::Claims(Source {
        path: path.to_owned(),
        claims: collected.claims,
        document: collected.document,
    }))
}

// ---------------------------------------------------------------------------------------------
// Pairing.

#[derive(Debug, PartialEq)]
struct Pair {
    earlier: Vec<Claim>,
    current: Vec<Claim>,
}

fn shares(a: &str, b: &str) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Every subject word of the narrower claim prefix-matches a word of the other.
fn same_subject(a: &Claim, b: &Claim) -> bool {
    let (small, large) = if a.subjects.len() <= b.subjects.len() {
        (a, b)
    } else {
        (b, a)
    };
    !small.subjects.is_empty()
        && small
            .subjects
            .iter()
            .all(|w| large.subjects.iter().any(|x| shares(w, x)))
}

/// The same unit and direction, magnitudes within a factor of two, and the same subject.
fn compatible(a: &Claim, b: &Claim) -> bool {
    let within = |x: &Claim, y: &Claim| {
        y.lo.cmp_value(halve(x.lo)) != Ordering::Less
            && y.hi.cmp_value(double(x.hi)) != Ordering::Greater
    };
    a.unit == b.unit
        && a.direction == b.direction
        && a.lo.mantissa > 0
        && b.lo.mantissa > 0
        && (within(a, b) || within(b, a))
        && same_subject(a, b)
}

fn halve(v: Bound) -> Bound {
    Bound {
        mantissa: v.mantissa * 5,
        decimals: v.decimals + 1,
    }
}

fn double(v: Bound) -> Bound {
    Bound {
        mantissa: v.mantissa * 2,
        decimals: v.decimals,
    }
}

/// Pairs whose members are each other's only compatible claims; a range may gather several
/// single values that are compatible with nothing else. Ambiguous claims stay unpaired.
fn pair(earlier: &Source, current: &Source, budget: &ScanBudget<'_>) -> Option<Vec<Pair>> {
    let a = &earlier.claims;
    let b = &current.claims;
    let mut compat_a: Vec<Vec<usize>> = Vec::with_capacity(a.len());
    for x in budget.iter(a) {
        let x = x.ok()?;
        compat_a.push((0..b.len()).filter(|&j| compatible(x, &b[j])).collect());
    }
    let compat_b: Vec<Vec<usize>> = (0..b.len())
        .map(|j| (0..a.len()).filter(|&i| compat_a[i].contains(&j)).collect())
        .collect();
    budget.token().checkpoint().ok()?;
    let mut pairs = Vec::new();
    let mut used_b = vec![false; b.len()];
    for (i, claim) in a.iter().enumerate() {
        let group = &compat_a[i];
        if group.is_empty() || group.iter().any(|&j| compat_b[j] != [i] || used_b[j]) {
            continue;
        }
        if group.len() > 1 && !(claim.range() && group.iter().all(|&j| !b[j].range())) {
            continue;
        }
        for &j in group {
            used_b[j] = true;
        }
        pairs.push(Pair {
            earlier: vec![claim.clone()],
            current: group.iter().map(|&j| b[j].clone()).collect(),
        });
    }
    // A range in the current source gathering single earlier values.
    for (j, claim) in b.iter().enumerate() {
        let group = &compat_b[j];
        if used_b[j] || !claim.range() || group.len() < 2 {
            continue;
        }
        if group.iter().any(|&i| compat_a[i] != [j] || a[i].range()) {
            continue;
        }
        used_b[j] = true;
        pairs.push(Pair {
            earlier: group.iter().map(|&i| a[i].clone()).collect(),
            current: vec![claim.clone()],
        });
    }
    pairs.sort_by_key(|p| (p.earlier[0].line, p.current[0].line));
    Some(pairs)
}

fn extremes(claims: &[Claim]) -> (Bound, Bound) {
    let mut lo = claims[0].lo;
    let mut hi = claims[0].hi;
    for claim in &claims[1..] {
        if claim.lo.cmp_value(lo) == Ordering::Less {
            lo = claim.lo;
        }
        if claim.hi.cmp_value(hi) == Ordering::Greater {
            hi = claim.hi;
        }
    }
    (lo, hi)
}

/// The coarsest precision at which both bound pairs agree, when they do.
fn agreement(pair: &Pair) -> Option<u32> {
    let (a_lo, a_hi) = extremes(&pair.earlier);
    let (b_lo, b_hi) = extremes(&pair.current);
    Some(a_lo.agrees(b_lo)?.min(a_hi.agrees(b_hi)?))
}

fn scope(claims: &[Claim], source: &Source) -> Vec<(String, u32)> {
    let mut seen: Vec<(String, u32)> = Vec::new();
    for qualifier in claims
        .iter()
        .flat_map(|c| c.qualifiers.iter())
        .chain(&source.document)
    {
        if seen.len() < MAX_QUALIFIERS && !seen.iter().any(|(text, _)| *text == qualifier.0) {
            seen.push(qualifier.clone());
        }
    }
    seen
}

fn same_scope(a: &[(String, u32)], b: &[(String, u32)]) -> bool {
    let set = |list: &[(String, u32)]| {
        list.iter()
            .map(|(t, _)| t.to_lowercase())
            .collect::<BTreeSet<_>>()
    };
    set(a) == set(b)
}

// ---------------------------------------------------------------------------------------------
// Rendering.

/// A qualifier as its closed cue (fixed text) and each following word as a guarded value.
fn push_qualifier(text: &mut FactText, qualifier: &str) -> Option<()> {
    let mut words = qualifier.split(' ');
    let cue = words.next()?;
    text.literal(QUALIFIER_CUES.iter().find(|known| **known == cue)?)?;
    for word in words {
        text.literal(" ")?;
        text.push(&render_token(TokenKind::Value, word)?)?;
    }
    Some(())
}

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

fn render(earlier: &Source, current: &Source, pairs: &[Pair], style: Style) -> Option<FactText> {
    if pairs.is_empty() {
        return None;
    }
    let cite_style = if style.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let at = |line: u32| {
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: false,
        })
    };
    let mut text = FactText::new(style.max_bytes);
    text.literal("Reported numbers in ")?;
    text.push(&render_citation(&earlier.path, None, cite_style)?)?;
    text.literal(" and ")?;
    text.push(&render_citation(&current.path, None, cite_style)?)?;
    if style.prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
    text.literal(":")?;
    let values = |text: &mut FactText, claims: &[Claim], path: &str| -> Option<()> {
        for (n, claim) in claims.iter().take(MAX_VALUES).enumerate() {
            if n > 0 {
                text.literal(", ")?;
            }
            text.push(&render_token(TokenKind::Value, &claim.lo.text())?)?;
            if claim.range() {
                text.literal("\u{2013}")?;
                text.push(&render_token(TokenKind::Value, &claim.hi.text())?)?;
            }
            text.literal(claim.unit.symbol())?;
            text.literal(" (")?;
            text.push(&render_citation(path, at(claim.line), cite_style)?)?;
            text.literal(")")?;
        }
        if claims.len() > MAX_VALUES {
            text.literal(", and ")?;
            text.push(&render_token(
                TokenKind::Value,
                &(claims.len() - MAX_VALUES).to_string(),
            )?)?;
            text.literal(" more")?;
        }
        Some(())
    };
    let stated = |text: &mut FactText, quals: &[(String, u32)], path: &str| -> Option<()> {
        if quals.is_empty() {
            return text.literal(", no stated inclusion qualifier");
        }
        text.literal(", qualifiers ")?;
        for (n, (qualifier, line)) in quals.iter().enumerate() {
            if n > 0 {
                text.literal(", ")?;
            }
            text.literal("`")?;
            push_qualifier(text, qualifier)?;
            text.literal("` (")?;
            text.push(&render_citation(path, at(*line), cite_style)?)?;
            text.literal(")")?;
        }
        Some(())
    };
    let precision = |text: &mut FactText, d: u32, unit: Unit| -> Option<()> {
        let step = Bound {
            mantissa: 1,
            decimals: d,
        }
        .text();
        text.push(&render_token(TokenKind::Value, &step)?)?;
        text.literal(unit.symbol())
    };
    for pair in pairs.iter().take(MAX_PAIRS) {
        let (qa, qb) = (scope(&pair.earlier, earlier), scope(&pair.current, current));
        let unit = pair.earlier[0].unit;
        text.literal("\n- ")?;
        match agreement(pair) {
            Some(d) if same_scope(&qa, &qb) => {
                text.literal("rounding only: ")?;
                values(&mut text, &pair.earlier, &earlier.path)?;
                text.literal(" and ")?;
                values(&mut text, &pair.current, &current.path)?;
                text.literal(" agree at ")?;
                precision(&mut text, d, unit)?;
            }
            agreed => {
                values(&mut text, &pair.earlier, &earlier.path)?;
                stated(&mut text, &qa, &earlier.path)?;
                text.literal("; ")?;
                values(&mut text, &pair.current, &current.path)?;
                stated(&mut text, &qb, &current.path)?;
                match agreed {
                    Some(d) => {
                        text.literal(": the values agree at ")?;
                        precision(&mut text, d, unit)?;
                        text.literal(
                            " but the stated scope differs; compare the inclusion rules above",
                        )?;
                    }
                    None => text
                        .literal(": differs beyond rounding; compare the inclusion rules above")?,
                }
            }
        }
    }
    if pairs.len() > MAX_PAIRS {
        text.literal("\n")?;
        text.push(&render_token(
            TokenKind::Value,
            &(pairs.len() - MAX_PAIRS).to_string(),
        )?)?;
        text.literal(" further pairs not listed (limit 6).")?;
    }
    Some(text)
}

// ---------------------------------------------------------------------------------------------
// Resolution and delivery.

enum Outcome {
    /// The source just read becomes the held source; nothing to deliver.
    Hold,
    Deliver(VerifiedFact),
    Nothing,
}

struct Prepared {
    outcome: Outcome,
    /// The returned lines of the source just read, when it has 1 to 64 claims.
    hold: Option<HeldReport>,
}

/// The returned lines of `current` as a held snapshot, from the observations themselves.
fn snapshot(current: &str, observed: &[Observation]) -> Option<HeldReport> {
    let mut lines = Vec::new();
    for item in observed.iter().filter(|o| o.path == current) {
        let first = item.first_line?;
        for (offset, digest) in item.line_sha256.iter().enumerate() {
            lines.push((
                first.checked_add(u32::try_from(offset).ok()?)?,
                digest.clone(),
            ));
        }
    }
    (!lines.is_empty() && lines.len() <= MAX_SPAN_LINES).then(|| HeldReport {
        path: current.to_owned(),
        lines,
    })
}

/// The held lines that still match the file, or `None` on any mismatch.
fn held_lines(text: &str, held: &HeldReport) -> Option<BTreeSet<u32>> {
    let live: Vec<&str> = text.split('\n').collect();
    let mut numbers = BTreeSet::new();
    for (number, digest) in &held.lines {
        let line = live.get((*number as usize).checked_sub(1)?)?;
        if line_sha256(line) != *digest {
            return None;
        }
        numbers.insert(*number);
    }
    (!numbers.is_empty()).then_some(numbers)
}

fn prepare(
    root: &Path,
    current: &str,
    observed: &[Observation],
    held: Option<HeldReport>,
    style: Style,
    budget: &ScanBudget<'_>,
) -> Option<Prepared> {
    let mut evidence = Evidence::open(
        root,
        budget.token(),
        ReadLimits {
            files: 2,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: 2 * MAX_FILE_BYTES,
        },
    )
    .ok()?;
    let text = evidence.load(current).ok()??;
    let spanned: Vec<Observation> = observed
        .iter()
        .filter(|o| o.path == current)
        .cloned()
        .collect();
    let numbers = generated::observed_lines(&text, &spanned)?;
    let now = match extract(current, &text, &numbers, budget)? {
        Extracted::Claims(source) if !source.claims.is_empty() => source,
        _ => {
            return Some(Prepared {
                outcome: Outcome::Nothing,
                hold: None,
            });
        }
    };
    let hold = snapshot(current, observed);
    let Some(held) = held.filter(|h| h.path != current) else {
        return Some(Prepared {
            outcome: Outcome::Hold,
            hold,
        });
    };
    let earlier_text = evidence.load(&held.path).ok()??;
    let nothing = |hold| {
        Some(Prepared {
            outcome: Outcome::Nothing,
            hold,
        })
    };
    let Some(earlier_numbers) = held_lines(&earlier_text, &held) else {
        return nothing(hold);
    };
    let before = match extract(&held.path, &earlier_text, &earlier_numbers, budget)? {
        Extracted::Claims(source) if !source.claims.is_empty() => source,
        _ => return nothing(hold),
    };
    let pairs = pair(&before, &now, budget)?;
    let Some(fact) = render(&before, &now, &pairs, style) else {
        return nothing(hold);
    };
    let verified = evidence.verify_cited(root)?;
    let Some(fact) = fact.finish(verified) else {
        return nothing(hold);
    };
    Some(Prepared {
        outcome: Outcome::Deliver(fact),
        hold,
    })
}

/// Whether this event may take part: the switch, an open request and a ranged source read.
fn admitted(settings: &AssistSettings, open: bool, returned: &[Observation]) -> bool {
    settings.fact_report_reconciliation && open && source_of(returned).is_some()
}

/// The first returned range of a Markdown or SVG file.
fn source_of(returned: &[Observation]) -> Option<&str> {
    returned
        .iter()
        .find(|o| {
            format_of(&o.path).is_some()
                && super::evidence::valid_relative_path(&o.path)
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
    let current = source_of(returned)?.to_owned();
    let (slot_id, held) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::ReportReconciliation, root)?;
        let TaskPayload::ReportReconciliation(held) = slot.payload else {
            return None;
        };
        if !admitted(cx.s, true, returned) {
            return None;
        }
        (slot.id, held.clone())
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        std::time::Duration::from_millis(100),
    ) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let style = Style {
        wiki: cx.wording.wiki,
        prefix: cx.wording.prefix,
        max_bytes: cx.wording.max_bytes,
    };
    let root_path = Path::new(root).to_owned();
    let (observed, path) = (returned.to_vec(), current.clone());
    let Ok(Some(prepared)) = job
        .blocking(
            ScanLimits {
                matches: 2 * MAX_SPAN_LINES + 2 * MAX_CLAIMS,
                bytes: 2 * MAX_FILE_BYTES as usize,
            },
            move |budget| prepare(&root_path, &path, &observed, held, style, budget),
        )
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    if let Some(hold) = prepared.hold
        && let Ok(mut hooks) = cx.state.agent_hooks.lock()
        && hooks.sessions.ticket(cx.key).as_ref() == Some(ticket)
    {
        hooks.sessions.replace_task_payload(
            cx.key,
            root,
            slot_id,
            TaskPayload::ReportReconciliation(Some(hold)),
        );
    }
    let Outcome::Deliver(fact) = prepared.outcome else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"report-reconciliation/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("reconcile:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ReportReconciliation, root)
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

// SPDX-License-Identifier: Apache-2.0
//! N19, decision A27: where a specification term is defined, and what each definition's status is.
//!
//! After a definition request and a completed Markdown read, compare exact-term sites in that file
//! and at most six additional Markdown files from a complete index reply. Sites need a defining
//! lead, glossary row or sentence. Headings establish scope. Each scoped marker must be
//! unambiguous. Only citations and closed status words appear
//! in the reply, and only a unique accepted site outside open questions is chosen.
//! When a comparison is unavailable, one verified definition from the returned lines can
//! be cited with the comparison marked unavailable.
//!
//! See A27 for the grammar, scan bounds and unsupported Markdown and historical definitions.

#[cfg(test)]
use super::budget::StopToken;
use super::budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::evidence::{Evidence, ReadLimits};
use super::render::{
    CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::search::{SearchCompleteness, classify, decode_reply};
use super::text::{TextFormat, live_spans};
use super::{Context, HookReason, HookReply, admit_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::{
    hook::{Observation, line_sha256},
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::{FIND_SCHEMA, FindKind, Outcome},
};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::AtomicBool;
use tokio::time::Instant;

const MAX_EXTRA_DOCS: usize = 6;
const MAX_SITES: usize = 8;
const SEARCH_LIMIT: usize = 32;
const MAX_LINE_BYTES: usize = 4096;
const SCAN_MATCHES: usize = 32_768;
const RETURNED_SCAN_RESERVE: std::time::Duration = std::time::Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Accepted,
    Proposed,
    Superseded,
    Deprecated,
    Draft,
    Decided,
}

impl Status {
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Proposed => "proposed",
            Self::Superseded => "superseded",
            Self::Deprecated => "deprecated",
            Self::Draft => "draft",
            Self::Decided => "decided",
        }
    }

    fn of(word: &str) -> Option<Self> {
        Some(match word {
            "accepted" => Self::Accepted,
            "proposed" => Self::Proposed,
            "superseded" => Self::Superseded,
            "deprecated" => Self::Deprecated,
            "draft" => Self::Draft,
            _ => return None,
        })
    }

    pub(super) fn accepted(self) -> bool {
        matches!(self, Self::Accepted | Self::Decided)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeclaredStatus {
    Clear(Status),
    Uncertain,
}

#[derive(Default)]
struct Scan {
    sites: Vec<u32>,
    markers: Vec<(u32, DeclaredStatus)>,
    /// Inclusive line ranges of "Open questions" sections.
    open: Vec<(u32, u32)>,
    headings: Vec<u32>,
}

impl Scan {
    /// The nearest marker in the site's section. Any uncertainty invalidates the comparison.
    fn scoped(&self, line: u32, budget: &ScanBudget<'_>) -> Option<Option<(u32, Status)>> {
        let next = self.headings.partition_point(|at| *at <= line);
        let start = self.headings.get(..next)?.last().copied().unwrap_or(0);
        let end = self.headings.get(next).copied().unwrap_or(u32::MAX);
        let first = self.markers.partition_point(|(at, _)| *at < start);
        let last = self.markers.partition_point(|(at, _)| *at < end);
        let mut nearest: Option<(u32, Status)> = None;
        for entry in budget.iter(&self.markers[first..last]) {
            let &(at, DeclaredStatus::Clear(status)) = entry.ok()? else {
                return None;
            };
            if let Some((previous, known)) = nearest {
                if status != known {
                    return None;
                }
                if at.abs_diff(line) >= previous.abs_diff(line) {
                    continue;
                }
            }
            nearest = Some((at, status));
        }
        Some(nearest)
    }

    fn open_at(&self, line: u32) -> Option<u32> {
        let next = self.open.partition_point(|(start, _)| *start <= line);
        let (start, end) = *self.open.get(next.checked_sub(1)?)?;
        (line <= end).then_some(start)
    }
}

pub(super) fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b >= 0x80
}

/// `term` (already lowercase) as a whole word of `text`, ignoring case.
pub(super) fn has_term(text: &str, term: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(found) = lower[from..].find(term) {
        let (start, end) = (from + found, from + found + term.len());
        if (start == 0 || !word_byte(bytes[start - 1]))
            && (end == bytes.len() || !word_byte(bytes[end]))
        {
            return true;
        }
        from = start + 1;
    }
    false
}

pub(super) fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&level) && line[level..].starts_with(' '))
        .then(|| (level, line[level..].trim().trim_end_matches('#').trim()))
}

fn list_body(text: &str) -> Option<&str> {
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| text.strip_prefix(m)) {
        return Some(rest.trim_start());
    }
    let digits = text.bytes().take(4).take_while(u8::is_ascii_digit).count();
    if !(1..=3).contains(&digits) {
        return None;
    }
    text[digits..]
        .strip_prefix(['.', ')'])?
        .strip_prefix(' ')
        .map(str::trim_start)
}

/// The text of a list item or quotation without its marker.
pub(super) fn block_text(line: &str) -> &str {
    let mut text = line.trim();
    while let Some(rest) = text.strip_prefix("> ").or_else(|| list_body(text)) {
        text = rest.trim_start();
    }
    text
}

fn plain(text: &str) -> &str {
    text.trim()
        .trim_matches(|c| "*_`\"'“”‘’".contains(c))
        .trim_end_matches(':')
        .trim()
}

fn meaning(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

fn table_site(line: &str, term: &str) -> bool {
    let Some((name, rest)) = line.trim_start_matches('|').split_once('|') else {
        return false;
    };
    let value = rest.split('|').next().unwrap_or("");
    plain(name).eq_ignore_ascii_case(term) && meaning(value)
}

fn lead_site(body: &str, term: &str) -> bool {
    ["**", "__", "*", "_"].iter().any(|delimiter| {
        let Some((inner, after)) = body
            .strip_prefix(delimiter)
            .and_then(|rest| rest.split_once(delimiter))
        else {
            return false;
        };
        if !plain(inner).eq_ignore_ascii_case(term) {
            return false;
        }
        let after = after.trim_start();
        if inner.trim_end().ends_with(':') {
            return meaning(after);
        }
        let after = after.to_ascii_lowercase();
        [":", "means ", "is ", "are "]
            .iter()
            .any(|verb| after.strip_prefix(verb).is_some_and(meaning))
    })
}

fn sentence_site(body: &str, term: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    let text = ["a ", "an ", "the "]
        .iter()
        .find_map(|article| lower.strip_prefix(article))
        .unwrap_or(&lower);
    let Some(rest) = text
        .strip_prefix(term)
        .and_then(|rest| rest.strip_prefix(' '))
    else {
        return false;
    };
    let rest = rest.trim_start();
    let content = |verb| rest.strip_prefix(verb).is_some_and(meaning);
    content("is ") || content("means ") || (content("are ") && rest.contains(" only when"))
}

/// Match one caller-validated definition line using the A27 forms.
pub(super) fn is_site(body: &str, term: &str) -> bool {
    if body.starts_with('|') {
        return table_site(body, term);
    }
    lead_site(body, term) || sentence_site(body, term)
}

/// A complete calendar date in ISO, day-month-year or month-day-year form.
fn dated(text: &str) -> bool {
    fn decimal<T: std::str::FromStr>(text: &str, min: usize, max: usize) -> Option<T> {
        ((min..=max).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
    }

    fn month(text: &str) -> Option<u8> {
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
        MONTHS
            .iter()
            .position(|name| text == *name || text == &name[..3])
            .map(|i| i as u8 + 1)
    }

    let text = text.strip_prefix("on ").unwrap_or(text);
    let mut words = text.split_ascii_whitespace();
    let date = match (words.next(), words.next(), words.next(), words.next()) {
        (Some(iso), None, None, None) => {
            let (year, rest) = iso.split_once('-').unwrap_or(("", ""));
            let (month, day) = rest.split_once('-').unwrap_or(("", ""));
            (
                decimal(year, 4, 4),
                decimal(month, 2, 2),
                decimal(day, 2, 2),
            )
        }
        (Some(first), Some(second), Some(year), None) => {
            let (month, day) = match month(first) {
                Some(month) => (
                    Some(month),
                    decimal(second.strip_suffix(',').unwrap_or(second), 1, 2),
                ),
                None => (month(second), decimal(first, 1, 2)),
            };
            (decimal(year, 4, 4), month, day)
        }
        _ => return false,
    };
    let (Some(year), Some(month), Some(day)) = date else {
        return false;
    };
    year > 0
        && time::Month::try_from(month)
            .is_ok_and(|month| time::Date::from_calendar_date(year, month, day).is_ok())
}

fn marker(line: &str) -> Option<DeclaredStatus> {
    let lower = line.to_ascii_lowercase();
    let lower = lower.trim_end();
    let text = lower.strip_suffix('.').unwrap_or(lower).trim_end();
    let text = ["**", "__", "*", "_"]
        .iter()
        .filter_map(|edge| text.strip_prefix(edge)?.strip_suffix(edge))
        .find(|inner| !inner.is_empty() && !inner.starts_with(['*', '_']))
        .unwrap_or(text);
    let explicit = text.strip_prefix("status:");
    let word = explicit.map_or(text, str::trim);
    if let Some(status) = Status::of(word) {
        return Some(DeclaredStatus::Clear(status));
    }
    if let Some(target) = word.strip_prefix("superseded by ") {
        return Some(if meaning(target) && !target.contains('?') {
            DeclaredStatus::Clear(Status::Superseded)
        } else {
            DeclaredStatus::Uncertain
        });
    }
    if let Some(after) = word
        .strip_prefix("decided")
        .filter(|s| s.starts_with(char::is_whitespace))
    {
        return Some(if dated(after.trim()) {
            DeclaredStatus::Clear(Status::Decided)
        } else {
            DeclaredStatus::Uncertain
        });
    }
    let queried = word
        .strip_suffix('?')
        .is_some_and(|word| Status::of(word.trim()).is_some());
    (explicit.is_some() || queried).then_some(DeclaredStatus::Uncertain)
}

/// An opening or closing code fence: its character, run length and the text after the run.
fn fence_run(line: &str) -> Option<(char, usize, &str)> {
    let text = line.trim_start();
    let ch = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = text.chars().take_while(|c| *c == ch).count();
    (run >= 3).then(|| (ch, run, &text[run..]))
}

/// Split at most one bounded line at a time, checking the stop token before each chunk.
fn bounded_lines<'a>(mut text: &'a str, budget: &ScanBudget<'_>) -> Option<Vec<&'a str>> {
    const CHUNK: usize = 256;
    budget.charge_bytes(text.len()).ok()?;
    let mut lines = Vec::new();
    while !text.is_empty() {
        let bytes = &text.as_bytes()[..text.len().min(MAX_LINE_BYTES + 1)];
        let mut end = None;
        for (index, chunk) in budget.iter(bytes.chunks(CHUNK)).enumerate() {
            if let Some(newline) = chunk.ok()?.iter().position(|&byte| byte == b'\n') {
                end = Some(index * CHUNK + newline);
                break;
            }
        }
        if let Some(at) = end {
            lines.push(&text[..at]);
            text = &text[at + 1..];
        } else {
            if text.len() > MAX_LINE_BYTES {
                return None;
            }
            lines.push(text);
            break;
        }
    }
    Some(lines)
}

/// Refuse uncertain or hidden metadata instead of interpreting it as Markdown prose.
fn unsupported_markup(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("aria-hidden")
        || [
            "<details",
            "<script",
            "<style",
            "<pre",
            "<textarea",
            "<template",
        ]
        .iter()
        .any(|tag| lower.contains(tag))
}

/// Exclude a physical line if any part of it lies in a comment.
fn commented(mut line: &str, inside: &mut bool, budget: &ScanBudget<'_>) -> Option<bool> {
    let mut found = *inside;
    loop {
        let delimiter = if *inside { "-->" } else { "<!--" };
        let Some((_, rest)) = line.split_once(delimiter) else {
            return Some(found);
        };
        budget.charge_matches(1).ok()?;
        found = true;
        *inside = !*inside;
        line = rest;
    }
}

#[cfg(test)]
fn scan(text: &str, term: &str) -> Scan {
    let idle = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&idle, None),
        ScanLimits {
            matches: SCAN_MATCHES,
            bytes: MAX_DOC_BYTES as usize,
        },
    );
    bounded_lines(text, &budget)
        .and_then(|lines| scan_until(&lines, term, &budget, MAX_SITES, None))
        .unwrap_or_default()
}

/// Each physical line as one whole statement for a whole-line parser (A68). Every inline code
/// span stays in place, including a leading or trailing operand, so a parser never sees a
/// fragment as the complete line. Any other inert gap that shares a line with live text, such
/// as an HTML comment or tag, makes the document unreadable here: nothing is returned. A line
/// with no live span is empty.
fn statement_lines(doc: &str, budget: &ScanBudget<'_>) -> Option<Vec<String>> {
    let mut raw = Vec::new();
    for line in budget.iter(doc.lines()) {
        raw.push(line.ok()?);
    }
    if raw.is_empty() {
        return Some(Vec::new());
    }
    let spans = live_spans(doc.as_bytes(), 1..=raw.len(), TextFormat::Markdown, budget).ok()?;
    let mut by_line: Vec<Vec<(usize, &str)>> = vec![Vec::new(); raw.len()];
    for span in budget.iter(spans) {
        let span = span.ok()?;
        let line = raw.get(span.line.checked_sub(1)?)?;
        let offset = (span.text.as_ptr() as usize).checked_sub(line.as_ptr() as usize)?;
        (offset + span.text.len() <= line.len()).then_some(())?;
        by_line[span.line - 1].push((offset, span.text));
    }
    let mut out = Vec::with_capacity(raw.len());
    for entry in budget.iter(by_line.into_iter().enumerate()) {
        let (index, mut parts) = entry.ok()?;
        if parts.is_empty() {
            out.push(String::new());
            continue;
        }
        let line = raw[index].trim_end_matches('\r');
        parts.sort_by_key(|(offset, _)| *offset);
        let mut text = String::with_capacity(line.len());
        let mut at = 0;
        for part in budget.iter(parts.into_iter().map(Some).chain([None])) {
            let (offset, part) = match part.ok()? {
                Some((offset, part)) => (offset, Some(part)),
                None => (line.len(), None),
            };
            let gap = line.get(at..offset)?;
            if !gap.trim().is_empty() {
                let trimmed = gap.trim();
                let code = inline_code(trimmed)?;
                text.push_str(&gap[..gap.len() - gap.trim_start().len()]);
                text.push_str(code);
                text.push_str(&gap[gap.trim_end().len()..]);
            } else {
                text.push_str(gap);
            }
            if let Some(part) = part {
                text.push_str(part);
                at = offset + part.len();
            }
        }
        out.push(text);
    }
    Some(out)
}

/// A gap that is exactly one inline code span, returned whole with its backticks.
fn inline_code(gap: &str) -> Option<&str> {
    let run = gap.bytes().take_while(|b| *b == b'`').count();
    if run == 0 || gap.len() < 2 * run + 1 {
        return None;
    }
    let close = &gap[gap.len() - run..];
    let inner = &gap[run..gap.len() - run];
    (close.bytes().all(|b| b == b'`')
        && !inner.contains(&gap[..run])
        && !inner.starts_with('`')
        && !inner.ends_with('`'))
    .then_some(gap)
}

/// Scan a document's statements (A68): each physical line's live spans with its inline code
/// kept in place. A document the reader cannot scan completely, one with another inert gap on a
/// live line, or one whose line split disagrees with the bounded lines yields nothing.
fn scan_visible(
    text: &str,
    lines: &[&str],
    term: &str,
    budget: &ScanBudget<'_>,
    max_sites: usize,
) -> Option<Scan> {
    let visible = statement_lines(text, budget)?;
    let visible: Vec<&str> = visible.iter().map(String::as_str).collect();
    (visible.len() == lines.len()).then_some(())?;
    scan_until(&visible, term, budget, max_sites, Some(lines))
}

/// Scan bounded lines and retain only definition sites and their scope boundaries.
fn scan_until(
    lines: &[&str],
    term: &str,
    budget: &ScanBudget<'_>,
    max_sites: usize,
    physical: Option<&[&str]>,
) -> Option<Scan> {
    let mut found = Scan::default();
    let mut fenced: Option<(char, usize)> = None;
    let mut comment = false;
    let mut quoted_paragraph = false;
    let mut leading = true;
    let mut open: Option<(usize, u32)> = None;
    // With `physical`, `lines` are the visible texts from the shared Markdown reader (A68): sites,
    // markers and headings are matched on that text only. Fences, indented code and comments are
    // already resolved there. The physical lines serve only to refuse hidden or uncertain markup
    // and front matter.
    for entry in budget.iter(lines.iter().enumerate()) {
        let (index, raw) = entry.ok()?;
        let number = index as u32 + 1;
        let line = raw.trim();
        if let Some(physical) = physical {
            let source = physical.get(index).copied().unwrap_or("");
            let source_text = source.trim();
            if leading && !source_text.is_empty() {
                if matches!(source_text.trim_start_matches('\u{feff}'), "---" | "+++") {
                    return None;
                }
                leading = false;
            }
            if unsupported_markup(source) {
                return None;
            }
            if line.is_empty() {
                quoted_paragraph = false;
                continue;
            }
        }
        let indent = raw.len() - raw.trim_start_matches([' ', '\t']).len();
        let indented = indent >= 4 || raw[..indent].contains('\t');
        if leading && !line.is_empty() {
            if matches!(line.trim_start_matches('\u{feff}'), "---" | "+++") {
                return None;
            }
            leading = false;
        }
        if physical.is_none()
            && let Some((ch, len)) = fenced
        {
            if !indented
                && fence_run(raw)
                    .is_some_and(|(c, n, rest)| c == ch && n >= len && rest.trim().is_empty())
            {
                fenced = None;
            }
            continue;
        }
        if physical.is_none() && comment {
            commented(line, &mut comment, budget)?;
            continue;
        }
        if line.is_empty() {
            quoted_paragraph = false;
            continue;
        }
        if physical.is_none() && indented {
            // A multiline tag can put its visibility attribute on an indented line.
            if line.to_ascii_lowercase().starts_with("aria-hidden") {
                return None;
            }
            continue;
        }
        let mut body = line;
        while let Some(rest) = list_body(body) {
            budget.charge_matches(1).ok()?;
            body = rest;
        }
        if body.starts_with('>') {
            quoted_paragraph = true;
            continue;
        }
        // Without a separating blank line we cannot distinguish a lazy quotation continuation
        // from new visible text. Refuse the comparison rather than silently omit a competitor.
        if quoted_paragraph {
            return None;
        }
        if let Some((ch, len, rest)) = fence_run(body)
            && !(ch == '`' && rest.contains('`'))
        {
            fenced = Some((ch, len));
            continue;
        }
        if commented(body, &mut comment, budget)? {
            continue;
        }
        if unsupported_markup(body) {
            return None;
        }
        let head = heading(line);
        if let Some((level, title)) = head {
            found.headings.push(number);
            if let Some((open_level, start)) = open
                && level <= open_level
            {
                found.open.push((start, number - 1));
                open = None;
            }
            if open.is_none() && title.to_ascii_lowercase().contains("open question") {
                open = Some((level, number));
            }
        }
        let content = head.map_or(body, |(_, title)| title);
        if let Some(status) = marker(content) {
            found.markers.push((number, status));
        }
        budget.charge_matches(0).ok()?;
        if head.is_none() && is_site(body, term) {
            found.sites.push(number);
            if found.sites.len() > max_sites {
                return None;
            }
        }
    }
    if let Some((_, start)) = open {
        found.open.push((start, lines.len() as u32));
    }
    Some(found)
}

/// Verify the read against the same bounded lines that will supply the definition sites.
fn observations_match(
    lines: &[&str],
    observed: &[&Observation],
    budget: &ScanBudget<'_>,
) -> Option<()> {
    for item in budget.iter(observed) {
        let item = item.ok()?;
        let (first, last) = (item.first_line?, item.last_line?);
        let span = lines.get(first.checked_sub(1)? as usize..last as usize)?;
        if span.is_empty() || span.len() != item.line_sha256.len() {
            return None;
        }
        for pair in budget.iter(span.iter().zip(&item.line_sha256)) {
            let (line, digest) = pair.ok()?;
            if line_sha256(line) != *digest {
                return None;
            }
        }
    }
    Some(())
}

/// The marker nearest to `line`; the one above it when two are equally near.
pub(super) fn nearest(markers: &[(u32, Status)], line: u32) -> Option<(u32, Status)> {
    markers
        .iter()
        .copied()
        .min_by_key(|(at, _)| (at.abs_diff(line), *at > line))
}

pub(super) type Markers = Vec<(u32, Status)>;

/// Every status marker and the "Open questions" line ranges of a document, outside code fences.
/// Sibling fact readers (decision A28) reuse this reader instead of keeping their own. The scan is
/// charged to the caller's budget, so it stops with its work. `None` when the budget stops or the
/// reader declines the document (front matter or an overlong line), so the caller refuses instead
/// of reading the document as having no markers.
pub(super) fn statuses_within(
    text: &str,
    budget: &ScanBudget<'_>,
) -> Option<(Markers, Vec<(u32, u32)>)> {
    let lines = bounded_lines(text, budget)?;
    let found = scan_until(&lines, "\u{1}", budget, MAX_SITES, None)?;
    let mut markers = Vec::new();
    for each in budget.iter(found.markers) {
        if let (at, DeclaredStatus::Clear(status)) = each.ok()? {
            markers.push((at, status));
        }
    }
    Some((markers, found.open))
}

/// The definition-site lines of a lowercase `term` in a checked fixture.
#[cfg(test)]
fn sites(text: &str, term: &str) -> Vec<u32> {
    scan(text, term).sites
}

struct Row {
    path: String,
    line: u32,
    marker: Option<(u32, Status)>,
    open: Option<u32>,
}

struct Settings {
    style: CitationStyle,
    prefix: bool,
    limit: usize,
}

/// A Markdown path that may be read and shown.
fn clean(path: &str) -> bool {
    is_prose(path) && safe_path(path) && !secret_marker(path)
}

fn prepare(
    root: &Path,
    shown: &Settings,
    term: &str,
    returned: &[Observation],
    extra: &[String],
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    if secret_marker(term) || term.chars().any(|c| c == '`' || c.is_control()) {
        return None;
    }
    let token = budget.token();
    let mut files = Evidence::open(
        root,
        token,
        ReadLimits {
            files: MAX_EXTRA_DOCS + 1,
            file_bytes: MAX_DOC_BYTES,
            total_bytes: MAX_DOC_BYTES * (MAX_EXTRA_DOCS as u64 + 1),
        },
    )
    .ok()?;
    let doc_path = returned.iter().find(|o| is_prose(&o.path))?.path.clone();
    if !clean(&doc_path) {
        return None;
    }
    let observed: Vec<&Observation> = returned.iter().filter(|o| o.path == doc_path).collect();
    let term = term.to_ascii_lowercase();
    let doc = files.load(&doc_path).ok()??;
    let lines = bounded_lines(&doc, budget)?;
    observations_match(&lines, &observed, budget)?;
    let first = scan_visible(&doc, &lines, &term, budget, MAX_SITES)?;
    let mut total = first.sites.len();
    let mut scanned = vec![(doc_path.clone(), first)];
    let mut seen = BTreeSet::from([doc_path.clone()]);
    for path in budget.iter(extra) {
        let path = path.ok()?;
        if !seen.insert(path.clone()) {
            continue;
        }
        if seen.len() > MAX_EXTRA_DOCS + 1 || !clean(path) {
            return None;
        }
        // A listed file that cannot be read would leave the set of definitions incomplete.
        let text = files.load(path).ok()??;
        let lines = bounded_lines(&text, budget)?;
        let found = scan_visible(&text, &lines, &term, budget, MAX_SITES - total)?;
        total += found.sites.len();
        scanned.push((path.clone(), found));
    }
    let mut rows = Vec::new();
    for entry in budget.iter(&scanned) {
        let (path, found) = entry.ok()?;
        for site in budget.iter(&found.sites) {
            let line = *site.ok()?;
            rows.push(Row {
                path: path.clone(),
                line,
                marker: found.scoped(line, budget)?,
                open: found.open_at(line),
            });
        }
    }
    if rows.len() < 2 || rows.len() > MAX_SITES || rows.iter().all(|row| row.marker.is_none()) {
        return None;
    }
    let text = render(&rows, &term, shown)?;
    // Every file read, including those with no site, must still be the one scanned.
    text.finish(files.verify_cited(root)?)
}

fn count(text: &mut FactText, number: usize) -> Option<()> {
    let digits = number.to_string();
    text.push(&render_token(TokenKind::Value, &digits)?)
}

fn definition_title(text: &mut FactText, term: &str, prefix: bool) -> Option<()> {
    text.literal("Definitions of `")?;
    for (index, word) in term.split(' ').enumerate() {
        if index > 0 {
            text.literal(" ")?;
        }
        text.push(&render_token(TokenKind::Value, word)?)?;
    }
    text.literal("`")?;
    if prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
    Some(())
}

fn returned_definition(
    root: &Path,
    path: &str,
    shown: &Settings,
    term: &str,
    returned: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let mut files = Evidence::open(
        root,
        budget.token(),
        ReadLimits {
            files: 1,
            file_bytes: MAX_DOC_BYTES,
            total_bytes: MAX_DOC_BYTES,
        },
    )
    .ok()?;
    let doc = files.load(path).ok()??;
    let lines = bounded_lines(&doc, budget)?;
    let observed: Vec<_> = returned.iter().filter(|item| item.path == path).collect();
    observations_match(&lines, &observed, budget)?;
    let term = term.to_ascii_lowercase();
    let scan = scan_visible(&doc, &lines, &term, budget, MAX_SITES)?;
    let mut visible = scan.sites.iter().copied().filter(|&line| {
        scan.open_at(line).is_none()
            && observed.iter().any(|item| {
                matches!((item.first_line, item.last_line), (Some(first), Some(last)) if (first..=last).contains(&line))
            })
    });
    let line = visible.next()?;
    if visible.next().is_some() {
        return None;
    }
    let mut text = FactText::new(shown.limit);
    definition_title(&mut text, &term, shown.prefix)?;
    text.literal(": a definition in the returned lines at ")?;
    text.push(&render_citation(
        path,
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: false,
        }),
        shown.style,
    )?)?;
    text.literal(". A comparison and accepted definition could not be established.")?;
    text.finish(files.verify_cited(root)?)
}

fn render(rows: &[Row], term: &str, shown: &Settings) -> Option<FactText> {
    let cite = |path: &str, line: u32| {
        render_citation(
            path,
            Some(LineAnchor {
                first: u64::from(line),
                through: None,
                outside: false,
            }),
            shown.style,
        )
    };
    let files = rows
        .iter()
        .map(|row| row.path.as_str())
        .collect::<BTreeSet<_>>()
        .len();
    let mut text = FactText::new(shown.limit);
    definition_title(&mut text, term, shown.prefix)?;
    text.literal(": ")?;
    count(&mut text, rows.len())?;
    text.literal(" sites in ")?;
    count(&mut text, files)?;
    text.literal(" files.")?;
    for row in rows {
        text.literal("\n- ")?;
        text.push(&cite(&row.path, row.line)?)?;
        match row.marker {
            Some((at, status)) => {
                text.literal(" ")?;
                text.literal(status.word())?;
                text.literal(" (marker ")?;
                text.push(&cite(&row.path, at)?)?;
                text.literal(")")?;
            }
            None => text.literal(" no status marker")?,
        }
        if let Some(at) = row.open {
            text.literal("; inside open questions (")?;
            text.push(&cite(&row.path, at)?)?;
            text.literal(")")?;
        }
    }
    let mut first = true;
    for word in ["superseded", "proposed", "draft", "deprecated"] {
        let sites: Vec<&Row> = rows
            .iter()
            .filter(|row| row.marker.is_some_and(|(_, status)| status.word() == word))
            .collect();
        if sites.is_empty() {
            continue;
        }
        text.literal(if first { "\nLabelled: " } else { "; " })?;
        first = false;
        text.literal(word)?;
        text.literal(" ")?;
        for (index, row) in sites.iter().enumerate() {
            if index > 0 {
                text.literal(", ")?;
            }
            text.push(&cite(&row.path, row.line)?)?;
        }
    }
    let open: Vec<&Row> = rows.iter().filter(|row| row.open.is_some()).collect();
    if !open.is_empty() {
        text.literal(if first {
            "\nLabelled: open "
        } else {
            "; open "
        })?;
        first = false;
        for (index, row) in open.iter().enumerate() {
            if index > 0 {
                text.literal(", ")?;
            }
            text.push(&cite(&row.path, row.line)?)?;
        }
    }
    if !first {
        text.literal(".")?;
    }
    let accepted: Vec<&Row> = rows
        .iter()
        .filter(|row| row.open.is_none() && row.marker.is_some_and(|(_, status)| status.accepted()))
        .collect();
    match accepted.as_slice() {
        [only] => {
            text.literal("\nAccepted: ")?;
            text.push(&cite(&only.path, only.line)?)?;
            text.literal(", the only site with an accepted marker.")?;
        }
        [] => {
            text.literal("\nNone chosen: no site outside open questions has an accepted marker.")?
        }
        _ => text.literal(
            "\nNone chosen: several sites outside open questions have accepted markers.",
        )?,
    }
    Some(text)
}

/// The Markdown files, other than the one read, that a complete text search of the index returned;
/// none when the reply is capped or partial, or names a path that may not be shown or read.
fn indexed_markdown(value: Value, read: &str, term: &str, limit: usize) -> Option<Vec<String>> {
    let reply = decode_reply(value)?;
    let SearchCompleteness::Complete(complete) = classify(&reply, limit) else {
        return None;
    };
    let reply = complete.reply();
    let consistent = matches!(
        (reply.outcome, reply.results.is_empty()),
        (Outcome::Found, false) | (Outcome::NothingFound, true)
    );
    if reply.query != term || reply.kind != Some(FindKind::Text) || !consistent {
        return None;
    }
    let mut found = Vec::new();
    for item in &reply.results {
        let path = item.path.clone();
        if item.kind != FindKind::Text || item.line == 0 || !safe_path(&path) {
            return None;
        }
        if path == read || !is_prose(&path) {
            continue;
        }
        if !clean(&path) {
            return None;
        }
        if !found.contains(&path) {
            found.push(path);
            if found.len() > MAX_EXTRA_DOCS {
                return None;
            }
        }
    }
    Some(found)
}

/// Whether this event may start a definition lookup: the switch, an open request and a prose read.
fn admitted(settings: &AssistSettings, term: Option<&str>, returned: &[Observation]) -> bool {
    settings.fact_term_definitions && term.is_some() && returned.iter().any(|o| clean(&o.path))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let limit = SEARCH_LIMIT.min(usize::try_from(cx.s.find_text_hits).ok()?);
    if limit == 0 {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (term, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::Definition, root)?;
        let TaskPayload::Definition(term) = slot.payload else {
            return None;
        };
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, Some(term), returned)
        {
            return None;
        }
        (term.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let read = returned.iter().find(|o| is_prose(&o.path))?.path.clone();
    if !clean(&read) {
        return nothing();
    }
    let mut arguments = Map::new();
    arguments.insert("query".into(), json!(term));
    arguments.insert("kind".into(), json!("text"));
    arguments.insert("limit".into(), json!(limit));
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(false));
    let search_cutoff = cutoff.checked_sub(RETURNED_SCAN_RESERVE).unwrap_or(cutoff);
    let remaining = search_cutoff.saturating_duration_since(Instant::now());
    let extra = job
        .search(Box::pin(read_within(
            cx,
            index,
            "airk_find_code",
            arguments,
            remaining,
        )))
        .await
        .ok()
        .flatten()
        .and_then(|response| tool_reply(&response, FIND_SCHEMA))
        .and_then(|reply| indexed_markdown(reply, &read, &term, limit));
    let root_path = Path::new(root).to_owned();
    let returned = returned.to_vec();
    let shown = Settings {
        style: if cx.wording.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        },
        prefix: cx.wording.prefix,
        limit: cx.wording.max_bytes,
    };
    let name = term.clone();
    let Ok(Some(prepared)) = job
        .blocking(
            ScanLimits {
                matches: SCAN_MATCHES,
                bytes: MAX_DOC_BYTES as usize * (MAX_EXTRA_DOCS + 1),
            },
            move |budget| {
                extra
                    .as_deref()
                    .and_then(|extra| prepare(&root_path, &shown, &name, &returned, extra, budget))
                    .or_else(|| {
                        returned_definition(&root_path, &read, &shown, &name, &returned, budget)
                    })
            },
        )
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"term-definition/1",
        &[
            index.as_bytes(),
            prepared.root().as_os_str().as_encoded_bytes(),
            prepared.text().as_bytes(),
        ],
    );
    let fact = format!("definitions:{digest}");
    let reply = admit_after_read(cx, &fact, prepared, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::Definition, root)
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

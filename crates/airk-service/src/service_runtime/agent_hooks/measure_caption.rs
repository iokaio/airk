// SPDX-License-Identifier: Apache-2.0
//! N38, decision A48: whether a visible caption keeps the measure, denominator and inclusion rule
//! of the source it cites, before a headline is published in a brief.
//!
//! After an explicit request to draft a brief, summary, announcement or slides for a named
//! audience and a completed read, the returned lines of the file read are scanned for a visible
//! measure claim: a percentage or multiplier (`40–65%`, `+800%`, `−20%`, `9×`) with exactly one
//! direction word (`faster`, `slower`, `lower`, ...) and no negation.
//!
//! - **Visible text.** Complete live Markdown claim lines or individual visible spans inside
//!   a supported SVG text element. Metadata, comments and hidden spans supply no operands.
//! - **Source.** A Markdown file linked (not as an image) from the claim line, or, for an SVG, a
//!   Markdown file that embeds it as an image and that a complete text search of the index
//!   returns for its file name; more than six candidates, or an incomplete search, refuse.
//! - **Scope.** A link fragment binds its heading's section; an unmatched fragment refuses.
//!   Otherwise every source line that states a claimed value with the same unit and sign must lie
//!   in one level-two section of one source. Only that scope's prose and headings supply the
//!   denominator words, the inclusion words and the unnegated opposite direction word.
//! - **Eligibility.** A source or caption that is marked internal, confidential or not for
//!   publication, in prose, a heading or its front matter, refuses, as does front matter that
//!   cannot be read with certainty. Reporting periods (month or quarter with its year, fiscal
//!   years, calendar years) must be equal in the caption and the scope; a vague period refuses.
//!
//! Output holds guarded paths and lines, the claim's signed numbers, and the denominator,
//! inclusion and opposite words observed in that scope. It does not infer that the caption states
//! the whole set, and it does not claim a value is absent. It quotes no prose. Without one
//! supported claim, a scoped source and at least one source word or opposite finding, nothing is
//! delivered.

use super::budget::{Resolution, ScanBudget, ScanLimits, checked_u64};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{has_term, heading};
use super::evidence::{Evidence, ReadLimits};
use super::frontmatter::{self, Audience};
use super::render::{
    CitationStyle, ClaimText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::search::{self, SearchCompleteness};
use super::text::{LiveSpan, StructuralSpans, TextFormat, markup_spans};
use super::{
    Context, HookReason, HookReply, Wording, admit_after_read, generated, read_within, tool_reply,
};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{
    hook::{Observation, line_sha256},
    settings::AssistSettings,
    tools::{FIND_SCHEMA, Live},
};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const MAX_SOURCES: usize = 6;
/// Claim lines of one SVG caption; more is refused rather than cut.
const MAX_CLAIM_LINES: usize = 4;
/// Measures one line may hold; more refuses rather than silently dropping one.
const MAX_MEASURES: usize = 8;
const MAX_WORDS: usize = 6;
pub(super) const SEARCH_LIMIT: usize = 32;
const MAX_LINE_BYTES: usize = 1024;
const MAX_LINKS: usize = 16;
const MAX_PERIODS: usize = 16;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 1 + MAX_SOURCES,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: 1024 * 1024,
};
/// Lines scanned across all documents, and the bytes read.
const SCAN: ScanLimits = ScanLimits {
    matches: 256 * 1024,
    bytes: 1024 * 1024,
};

/// Denominator words and the name each is reported under.
const DENOMINATORS: [(&str, &str); 22] = [
    ("mean", "mean"),
    ("means", "mean"),
    ("median", "median"),
    ("average", "average"),
    ("p50", "p50"),
    ("p90", "p90"),
    ("p95", "p95"),
    ("p99", "p99"),
    ("per call", "per call"),
    ("per request", "per request"),
    ("per second", "per second"),
    ("per operation", "per operation"),
    ("calls/s", "calls/s"),
    ("ops/s", "ops/s"),
    ("requests/s", "requests/s"),
    ("throughput", "throughput"),
    ("latency", "latency"),
    ("microseconds", "microseconds"),
    ("milliseconds", "milliseconds"),
    ("nanoseconds", "nanoseconds"),
    ("µs", "microseconds"),
    ("ms", "milliseconds"),
];
const INCLUSIONS: [&str; 11] = [
    "steady state",
    "same machine",
    "same day",
    "one machine",
    "loopback",
    "persistent",
    "warm",
    "cold start",
    "excluding",
    "except",
    "sequential",
];
const DIRECTIONS: [(&str, &str); 12] = [
    ("faster", "slower"),
    ("slower", "faster"),
    ("higher", "lower"),
    ("lower", "higher"),
    ("better", "worse"),
    ("worse", "better"),
    ("smaller", "larger"),
    ("larger", "smaller"),
    ("more", "fewer"),
    ("fewer", "more"),
    ("quicker", "slower"),
    ("cheaper", "costlier"),
];
const NEGATIONS: [&str; 16] = [
    "not", "never", "no", "none", "nor", "without", "isn't", "aren't", "wasn't", "weren't",
    "don't", "doesn't", "didn't", "cannot", "can't", "won't",
];
/// Audience restrictions that make a source or caption ineligible for an external brief.
const RESTRICTED: [&str; 8] = [
    "internal only",
    "internal use only",
    "confidential",
    "do not share",
    "do not distribute",
    "not for publication",
    "not for external",
    "embargoed",
];
/// A heading word that marks its document's content as restricted.
const RESTRICTED_HEADINGS: [&str; 4] = ["internal", "confidential", "private", "embargoed"];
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
/// Period words the hook cannot resolve to a calendar period.
const VAGUE_PERIODS: [&str; 10] = [
    "quarter",
    "quarterly",
    "month",
    "monthly",
    "weekly",
    "ytd",
    "mtd",
    "qtd",
    "yesterday",
    "fortnight",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Measure {
    sign: &'static str,
    /// The values a claim names: one, or the two ends of a range.
    values: Vec<String>,
    times: bool,
}

/// The digit run starting at `i`, consumed once; `None` when it holds more than nine integer or
/// six fraction digits. The integer component is parsed through the checked reader.
fn number_at(bytes: &[u8], i: usize, scan: &ScanBudget<'_>) -> Result<(usize, Option<usize>), ()> {
    let mut end = i;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        scan.checkpoint().map_err(|_| ())?;
        end += 1;
    }
    let integer_end = end;
    let integer = integer_end - i;
    let mut valid = (1..=9).contains(&integer)
        && str::from_utf8(&bytes[i..integer_end])
            .ok()
            .is_some_and(|text| checked_u64(text).is_some());
    if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
        let fraction = end + 1;
        end = fraction;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            scan.checkpoint().map_err(|_| ())?;
            end += 1;
        }
        if end - fraction > 6 {
            valid = false;
        }
    }
    Ok((end, valid.then_some(end)))
}

/// Percentages and multipliers on one line: `40%`, `40–65%`, `+800%`, `−20%`, `9×`, `2x`. Every
/// digit run is read once; cancellation is checked inside long lines and each measure is charged.
/// `Err` when the line holds more measures than the bound or the scan is stopped.
fn measures(text: &str, scan: &ScanBudget<'_>) -> Result<Vec<Measure>, ()> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    scan.charge_bytes(bytes.len()).map_err(|_| ())?;
    while i < bytes.len() {
        scan.checkpoint().map_err(|_| ())?;
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let boundary =
            start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.');
        let (run_end, valid) = number_at(bytes, start, scan)?;
        let Some(end) = valid.filter(|_| boundary) else {
            i = run_end.max(start + 1);
            continue;
        };
        let mut values = vec![text[start..end].to_owned()];
        let mut j = end;
        let rest = &text[j..];
        for dash in ["–", "—", "-", " to "] {
            if let Some(after) = rest.strip_prefix(dash)
                && after.as_bytes().first().is_some_and(u8::is_ascii_digit)
                && let (_, Some(e)) = number_at(after.as_bytes(), 0, scan)?
            {
                values.push(after[..e].to_owned());
                j += dash.len() + e;
                break;
            }
        }
        let tail = &text[j..];
        let (times, unit_len) = if tail.starts_with('%') {
            (false, 1)
        } else if tail.starts_with('×') {
            (true, '×'.len_utf8())
        } else if tail.starts_with('x')
            && !tail[1..].starts_with(|c: char| c.is_ascii_alphanumeric())
        {
            (true, 1)
        } else {
            i = j.max(start + 1);
            continue;
        };
        let before = &text[..start];
        let signed_by = |marker: &str| {
            before
                .strip_suffix(marker)
                .is_some_and(|head| !head.ends_with(|c: char| c.is_ascii_alphanumeric()))
        };
        let sign = if signed_by("+") {
            "+"
        } else if signed_by("-") || signed_by("−") {
            "-"
        } else {
            ""
        };
        if out.len() == MAX_MEASURES {
            return Err(());
        }
        scan.charge_matches(1).map_err(|_| ())?;
        out.push(Measure {
            sign,
            values,
            times,
        });
        i = j + unit_len;
    }
    Ok(out)
}

fn negated(text: &str, scan: &ScanBudget<'_>) -> Result<bool, ()> {
    let normalized = text.to_ascii_lowercase().replace(['’', '‘'], "'");
    for word in scan.iter(normalized.split(|c: char| !(c.is_ascii_alphanumeric() || c == '\''))) {
        if NEGATIONS.contains(&word.map_err(|_| ())?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The one direction word of a claim, or an error when it names several.
fn direction(
    text: &str,
    scan: &ScanBudget<'_>,
) -> Result<Option<(&'static str, &'static str)>, ()> {
    let lower = text.to_ascii_lowercase();
    let mut found = None;
    for candidate in scan.iter(DIRECTIONS) {
        let candidate = candidate.map_err(|_| ())?;
        if has_term(&lower, candidate.0) && found.replace(candidate).is_some() {
            return Err(());
        }
    }
    Ok(found)
}

fn normal(text: &str, scan: &ScanBudget<'_>) -> Option<String> {
    let mut chars = text.chars().peekable();
    let mut previous = ' ';
    let mut normalized = String::with_capacity(text.len());
    while let Some(ch) = chars.next() {
        scan.checkpoint().ok()?;
        let joined = ch == '-'
            && previous.is_ascii_alphabetic()
            && chars.peek().is_some_and(char::is_ascii_alphabetic);
        normalized.push(if joined { ' ' } else { ch.to_ascii_lowercase() });
        previous = ch;
    }
    Some(normalized)
}

fn year(word: &str) -> bool {
    word.len() == 4
        && (word.starts_with("19") || word.starts_with("20"))
        && word.bytes().all(|b| b.is_ascii_digit())
}

/// Reporting periods a text names, a month, quarter or half joined to the year that follows it;
/// `Err` for a period word the hook cannot resolve.
fn periods(text: &str, scan: &ScanBudget<'_>) -> Result<Vec<String>, ()> {
    scan.charge_bytes(text.len()).map_err(|_| ())?;
    let mut words = scan
        .iter(text.split_ascii_whitespace().flat_map(|chunk| {
            chunk
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|word| !word.is_empty())
        }))
        .peekable();
    let mut out = BTreeSet::new();
    while let Some(original) = words.next() {
        let original = original.map_err(|_| ())?;
        let lower = original.to_ascii_lowercase();
        let word = lower.as_str();
        if VAGUE_PERIODS.contains(&word) {
            return Err(());
        }
        let next = match words.peek() {
            Some(Ok(next)) => Some(*next),
            Some(Err(_)) => return Err(()),
            None => None,
        };
        let month = MONTHS.contains(&word)
            && (word != "may"
                || original == "May" && next.is_some_and(|n| checked_u64(n).is_some()));
        let part = word.len() == 2
            && matches!(word.as_bytes()[0], b'q' | b'h')
            && word.as_bytes()[1].is_ascii_digit();
        let fiscal = word
            .strip_prefix("fy")
            .is_some_and(|n| (2..=4).contains(&n.len()) && checked_u64(n).is_some());
        if month || part {
            if let Some(next) = next.filter(|next| year(next)) {
                words.next().ok_or(())?.map_err(|_| ())?;
                out.insert(format!("{word} {next}"));
            } else {
                out.insert(lower);
            }
        } else if fiscal || year(word) {
            out.insert(lower);
        }
        if out.len() > MAX_PERIODS {
            return Err(());
        }
    }
    Ok(out.into_iter().collect())
}

fn collect_periods(text: &str, output: &mut BTreeSet<String>, scan: &ScanBudget<'_>) -> Option<()> {
    for period in scan.iter(periods(text, scan).ok()?) {
        let period = period.ok()?;
        if output.len() == MAX_PERIODS && !output.contains(&period) {
            return None;
        }
        output.insert(period);
    }
    Some(())
}

fn public_document(text: &str, lines: &[LiveSpan<'_>], scan: &ScanBudget<'_>) -> Option<()> {
    scan.checkpoint().ok()?;
    if text.starts_with('\u{feff}') || frontmatter::audience(text) != Audience::Public {
        return None;
    }
    for span in scan.iter(lines) {
        let lower = normal(span.ok()?.text, scan)?;
        for phrase in scan.iter(RESTRICTED) {
            if has_term(&lower, phrase.ok()?) {
                return None;
            }
        }
        if let Some((_, title)) = heading(lower.trim()) {
            for word in scan.iter(RESTRICTED_HEADINGS) {
                if has_term(title, word.ok()?) {
                    return None;
                }
            }
        }
    }
    Some(())
}

fn is_svg(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".svg")
}

/// A relative link target resolved against `dir`, without an anchor; `None` for anything else.
pub(super) fn resolve(dir: &str, target: &str) -> Option<String> {
    let target = target.split(['#', '?']).next()?.trim();
    if target.is_empty()
        || target.contains("://")
        || target.starts_with('/')
        || target.starts_with("mailto:")
    {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    let path = parts.join("/");
    safe_path(&path).then_some(path)
}

/// The fragment of a link target, `#section`, lowercased.
fn fragment(target: &str) -> Option<String> {
    let (_, fragment) = target.split_once('#')?;
    let fragment = fragment.trim();
    (!fragment.is_empty()).then(|| fragment.to_ascii_lowercase())
}

/// A heading's anchor in the common Markdown form: lowercase, spaces as hyphens, punctuation
/// other than hyphens and underscores removed.
fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// Inline paths from one uninterrupted live Markdown span. Escapes and compound links refuse
/// rather than manufacturing a binding from separate spans.
pub(super) struct InlineLink<'a> {
    pub(super) target: &'a str,
    pub(super) label: &'a str,
    pub(super) image: bool,
}

pub(super) fn links<'a>(line: &'a str, scan: &ScanBudget<'_>) -> Option<Vec<InlineLink<'a>>> {
    if line.len() > MAX_LINE_BYTES {
        return None;
    }
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut open = None;
    let mut escaped = false;
    let mut at = 0;
    let mut from = 0;
    for item in scan.iter(bytes.iter().copied().enumerate()) {
        let (index, byte) = item.ok()?;
        if index < from {
            continue;
        }
        let previous = at;
        at = index;
        if escaped {
            escaped = false;
            open = None;
            continue;
        }
        match byte {
            b'\\' => {
                escaped = true;
                open = None;
            }
            b'[' => {
                open = Some((
                    index,
                    index > 0
                        && bytes[previous] == b'!'
                        && (previous == 0 || bytes[previous - 1] != b'\\'),
                ))
            }
            b']' => {
                let Some((start, image)) = open.take() else {
                    continue;
                };
                let Some(body) = line[index + 1..].strip_prefix('(') else {
                    continue;
                };
                let (operand, _) = body.split_once(')')?;
                let target = if let Some((target, title)) = operand.split_once(char::is_whitespace)
                {
                    let title = title.trim();
                    let Some(quote) = title
                        .chars()
                        .next()
                        .filter(|quote| matches!(quote, '\'' | '"'))
                    else {
                        continue;
                    };
                    let Some(middle) = title
                        .strip_prefix(quote)
                        .and_then(|rest| rest.strip_suffix(quote))
                    else {
                        continue;
                    };
                    if middle.contains([quote, '\\', '(']) {
                        continue;
                    }
                    target
                } else {
                    operand
                };
                if target.is_empty()
                    || target.contains(|c: char| {
                        c.is_whitespace() || matches!(c, '(' | '<' | '>' | '\\' | '&')
                    })
                {
                    continue;
                }
                if out.len() == MAX_LINKS {
                    return None;
                }
                out.push(InlineLink {
                    target,
                    label: &line[start + 1..index],
                    image,
                });
                from = index + 3 + operand.len();
            }
            _ => {}
        }
    }
    Some(out)
}

pub(super) fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

pub(super) fn source_spans<'a>(
    text: &'a str,
    format: TextFormat,
    scan: &ScanBudget<'_>,
) -> Option<StructuralSpans<'a>> {
    let spans = markup_spans(text.as_bytes(), format, scan).ok()?;
    public_document(text, &spans.live, scan)?;
    Some(spans)
}

fn svg_body<'a>(
    text: &'a str,
    spans: StructuralSpans<'a>,
    scan: &ScanBudget<'_>,
) -> Option<Vec<LiveSpan<'a>>> {
    let root = spans.markup.first()?;
    if quoted_attribute(root, "xmlns", scan)?
        .is_some_and(|namespace| namespace != "http://www.w3.org/2000/svg")
    {
        return None;
    }
    if root.name != "svg" || root.closing || root.empty || root.depth != 0 || spans.markup_comments
    {
        return None;
    }
    let mut active = None;
    let mut metadata = None;
    let mut markup = scan.iter(&spans.markup).peekable();
    let mut output = Vec::new();
    // Markup operands and live text are separately ordered by source position. Never merge
    // spans across markup or treat metadata as the contents of a visible text element.
    for span in scan.iter(spans.live) {
        let span = span.ok()?;
        if span.line < root.line {
            return None;
        }
        let offset = span.text.as_ptr() as usize - text.as_ptr() as usize;
        loop {
            match markup.peek() {
                Some(Ok(tag)) if tag.offset < offset => {}
                Some(Err(_)) => return None,
                _ => break,
            }
            let tag = markup.next()?.ok()?;
            svg_text_step(tag, root.offset, &mut active, &mut metadata, scan)?;
        }
        if let Some((_, was_read)) = &mut active {
            if *was_read || span.text.contains('&') {
                return None;
            }
            *was_read = true;
            output.push(span);
        }
    }
    for tag in markup {
        svg_text_step(tag.ok()?, root.offset, &mut active, &mut metadata, scan)?;
    }
    Some(output)
}

fn svg_text_step(
    tag: &super::text::MarkupSpan<'_>,
    root: usize,
    active: &mut Option<(usize, bool)>,
    metadata: &mut Option<usize>,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    if tag.hidden
        || tag.depth == 0 && tag.offset != root && !tag.closing
        || !matches!(
            tag.name,
            "svg"
                | "g"
                | "title"
                | "desc"
                | "text"
                | "tspan"
                | "rect"
                | "path"
                | "line"
                | "circle"
                | "ellipse"
                | "polyline"
                | "polygon"
        )
    {
        return None;
    }
    if let Some(depth) = *metadata {
        if tag.depth > depth {
            return None;
        }
        *metadata = None;
    }
    if active.is_some() && !matches!(tag.name, "text" | "tspan") {
        return None;
    }
    if !tag.closing && !tag.empty && matches!(tag.name, "title" | "desc") {
        *metadata = Some(tag.depth);
    }
    if tag.name == "text" && tag.closing && active.is_some_and(|(depth, _)| depth == tag.depth) {
        *active = None;
    } else if !tag.closing && !tag.empty && tag.name == "text" {
        if tag.depth == 0 || active.is_some() {
            return None;
        }
        *active = Some((tag.depth, false));
    }
    for attr in scan.iter(&tag.attributes) {
        let attr = attr.ok()?;
        match attr.name {
            "style" | "class" | "filter" | "mask" | "clip-path" | "transform" | "font-size"
            | "textLength" | "fill-opacity" => return None,
            "display" if attr.value != Some("inline") => return None,
            "visibility" if attr.value != Some("visible") => return None,
            "opacity"
                if !attr
                    .value
                    .and_then(|v| v.parse::<f64>().ok())
                    .is_some_and(|value| value.is_finite() && value > 0.0 && value <= 1.0) =>
            {
                return None;
            }
            "fill" if attr.value == Some("none") || attr.value == Some("transparent") => {
                return None;
            }
            name if name.starts_with("on") => return None,
            _ => {}
        }
    }
    Some(())
}

/// Same-line coverage by byte position only. The raw file is never reinterpreted as prose.
fn complete_line(text: &str, span: &LiveSpan<'_>) -> bool {
    let start = span.text.as_ptr() as usize - text.as_ptr() as usize;
    let end = start + span.text.len();
    let bytes = text.as_bytes();
    (start == 0 || bytes[start - 1] == b'\n')
        && matches!(bytes.get(end), None | Some(b'\r' | b'\n'))
}

struct Claim {
    line: u64,
    measures: Vec<Measure>,
    direction: (&'static str, &'static str),
}

#[derive(Default)]
struct Found {
    /// Reported word, path and line of its first occurrence in the scope.
    denominators: Vec<(&'static str, String, u64)>,
    inclusions: Vec<(&'static str, String, u64)>,
    opposite: Vec<(String, u64)>,
}

/// One source: each line with its level-two section index, whether it is a table row, and its
/// heading if it is one.
struct Source {
    path: String,
    fragment: Option<String>,
    lines: Vec<(u32, String, usize, bool)>,
    headings: Vec<(u32, usize, String)>,
}

impl Source {
    fn new(
        path: String,
        fragment: Option<String>,
        spans: StructuralSpans<'_>,
        text: &str,
        scan: &ScanBudget<'_>,
    ) -> Option<Self> {
        let mut section = 0;
        let mut headings = Vec::new();
        let mut lines = Vec::new();
        for span in scan.iter(spans.live) {
            let span = span.ok()?;
            let number = u32::try_from(span.line).ok()?;
            let line = span.text;
            if !complete_line(text, &span) {
                if heading(line.trim()).is_some() {
                    return None;
                }
                continue;
            }
            if let Some((level, title)) = heading(line.trim()) {
                if level <= 2 {
                    section += 1;
                }
                headings.push((number, level, slug(title)));
            }
            lines.push((
                number,
                line.to_owned(),
                section,
                line.trim_start().starts_with('|'),
            ));
        }
        Some(Self {
            path,
            fragment,
            lines,
            headings,
        })
    }

    /// A cited heading through the next heading of the same or a higher level.
    fn fragment_range(&self, fragment: &str, scan: &ScanBudget<'_>) -> Option<(u32, u32)> {
        let mut start = None;
        let mut end = u32::MAX;
        let mut from_level = 0;
        for heading in scan.iter(&self.headings) {
            let (line, level, slug) = heading.ok()?;
            if slug == fragment {
                if start.replace(*line).is_some() {
                    return None;
                }
                from_level = *level;
            } else if start.is_some() && *level <= from_level && end == u32::MAX {
                end = *line;
            }
        }
        Some((start?, end))
    }
}

fn read_markdown(evidence: &mut Evidence<'_>, path: &str) -> Option<String> {
    evidence.load(path).ok()?
}

struct Inputs<'a> {
    returned: &'a [Observation],
    embedding: &'a [String],
    wording: Wording,
}

/// The scope that supplies qualifiers: a fragment's line range, or a level-two section.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Range(usize, u32, u32),
    Section(usize, usize),
}

pub(super) fn quoted_attribute<'a>(
    tag: &super::text::MarkupSpan<'a>,
    name: &str,
    scan: &ScanBudget<'_>,
) -> Option<Option<&'a str>> {
    for attr in scan.iter(&tag.attributes) {
        let attr = attr.ok()?;
        if attr.name.eq_ignore_ascii_case(name) {
            return attr.quoted.then_some(Some(attr.value?));
        }
    }
    Some(None)
}

fn embeds(
    spans: &StructuralSpans<'_>,
    path: &str,
    read: &str,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let mut found = false;
    let dir = dir_of(path);
    for tag in scan.iter(&spans.markup) {
        let tag = tag.ok()?;
        if ["base", "picture", "source", "script", "style"]
            .contains(&tag.name.to_ascii_lowercase().as_str())
        {
            return None;
        }
        if !tag.hidden && !tag.closing && tag.name.eq_ignore_ascii_case("img") {
            if quoted_attribute(tag, "srcset", scan)?.is_some() {
                return None;
            }
            if quoted_attribute(tag, "src", scan)?
                .and_then(|src| resolve(dir, src))
                .as_deref()
                == Some(read)
            {
                found = true;
            }
        }
    }
    for span in scan.iter(&spans.live) {
        for link in scan.iter(links(span.ok()?.text, scan)?) {
            let link = link.ok()?;
            if link.image
                && !link.label.contains('[')
                && resolve(dir, link.target).as_deref() == Some(read)
            {
                found = true;
            }
        }
    }
    Some(found)
}

fn prepare(root: &Path, inputs: &Inputs<'_>, scan: &ScanBudget<'_>) -> Option<VerifiedFact> {
    let mut evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    if inputs.returned.len() > 32 {
        return None;
    }
    let read = relevant_read(inputs.returned)?.path.as_str();
    let text = read_markdown(&mut evidence, read)?;
    let seen = observed_lines(&text, read, inputs.returned, scan)?;
    let svg = is_svg(read);
    let format = if svg {
        TextFormat::Svg
    } else {
        TextFormat::Markdown
    };
    let spans = source_spans(&text, format, scan)?;
    let lines = if svg {
        svg_body(&text, spans, scan)?
    } else {
        spans.live
    };
    let mut claims: Vec<Claim> = Vec::new();
    let mut caption_periods = BTreeSet::new();
    let mut linked = Vec::new();
    let limit = if svg { MAX_CLAIM_LINES } else { 1 };
    for item in scan.iter(lines) {
        let span = item.ok()?;
        let number = u32::try_from(span.line).ok()?;
        if !seen.contains(&number) {
            continue;
        }
        let visible = span.text;
        if svg {
            collect_periods(visible, &mut caption_periods, scan)?;
        }
        let measures = measures(visible, scan).ok()?;
        if measures.is_empty() {
            continue;
        }
        let Some(direction) = direction(visible, scan).ok()? else {
            continue;
        };
        if claims.len() == limit
            || negated(visible, scan).ok()?
            || claims
                .first()
                .is_some_and(|known| known.direction != direction)
            || !svg && !complete_line(&text, &span)
        {
            return None;
        }
        if !svg {
            collect_periods(visible, &mut caption_periods, scan)?;
            for link in scan.iter(links(visible, scan)?) {
                let link = link.ok()?;
                if !link.image
                    && let Some(path) = resolve(dir_of(read), link.target)
                    && is_prose(&path)
                {
                    let target = (path, fragment(link.target));
                    if linked.len() == MAX_SOURCES {
                        return None;
                    }
                    linked.push(target);
                }
            }
        }
        claims.push(Claim {
            line: u64::from(number),
            measures,
            direction,
        });
    }
    let opposite = claims.first()?.direction.1;

    let candidates = if svg {
        if inputs.embedding.len() > MAX_SOURCES {
            return None;
        }
        scan.iter(inputs.embedding)
            .map(|path| Some((path.ok()?.clone(), None)))
            .collect::<Option<Vec<_>>>()?
    } else {
        linked.sort();
        linked.dedup();
        linked
    };
    let mut sources = Vec::new();
    for candidate in scan.iter(candidates) {
        let (path, fragment) = candidate.ok()?;
        if path == read || !is_prose(&path) || !safe_path(&path) {
            return None;
        }
        let source = read_markdown(&mut evidence, &path)?;
        let spans = source_spans(&source, TextFormat::Markdown, scan)?;
        if svg && !embeds(&spans, &path, read, scan)? {
            continue;
        }
        sources.push(Source::new(path, fragment, spans, &source, scan)?);
    }

    let mut measures_claimed = BTreeSet::new();
    for claim in scan.iter(&claims) {
        for measure in scan.iter(&claim.ok()?.measures) {
            let measure = measure.ok()?;
            for value in scan.iter(&measure.values) {
                measures_claimed.insert((measure.times, measure.sign, value.ok()?.as_str()));
            }
        }
    }

    let mut scope = None;
    for item in scan.iter(sources.iter().enumerate()) {
        let (index, source) = item.ok()?;
        let range = match &source.fragment {
            Some(fragment) => Some(source.fragment_range(fragment, scan)?),
            None => None,
        };
        for item in scan.iter(&source.lines) {
            let (number, line, section, _) = item.ok()?;
            let here = match range {
                Some((start, end)) if (start..end).contains(number) => {
                    Scope::Range(index, start, end)
                }
                Some(_) => continue,
                None => Scope::Section(index, *section),
            };
            for measure in scan.iter(measures(line, scan).ok()?) {
                let measure = measure.ok()?;
                for value in scan.iter(&measure.values) {
                    if measures_claimed.contains(&(
                        measure.times,
                        measure.sign,
                        value.ok()?.as_str(),
                    )) {
                        if scope.is_some_and(|known| known != here) {
                            return None;
                        }
                        scope = Some(here);
                    }
                }
            }
        }
    }
    let scope = scope?;
    let source = match scope {
        Scope::Range(index, ..) | Scope::Section(index, _) => &sources[index],
    };
    let mut found = Found::default();
    let mut scoped_periods = BTreeSet::new();
    let mut seen_denominators = BTreeSet::new();
    let mut seen_inclusions = BTreeSet::new();
    for item in scan.iter(&source.lines) {
        let (number, line, in_section, table) = item.ok()?;
        let inside = match scope {
            Scope::Range(_, start, end) => (start..end).contains(number),
            Scope::Section(_, section) => *in_section == section,
        };
        if !inside || *table {
            continue;
        }
        collect_periods(line, &mut scoped_periods, scan)?;
        let lower = normal(line, scan)?;
        let number = u64::from(*number);
        for word in scan.iter(DENOMINATORS) {
            let (word, name) = word.ok()?;
            if has_term(&lower, word)
                && seen_denominators.insert(name)
                && found.denominators.len() < MAX_WORDS
            {
                found.denominators.push((name, source.path.clone(), number));
            }
        }
        for word in scan.iter(INCLUSIONS) {
            let word = word.ok()?;
            if has_term(&lower, word)
                && seen_inclusions.insert(word)
                && found.inclusions.len() < MAX_WORDS
            {
                found.inclusions.push((word, source.path.clone(), number));
            }
        }
        if has_term(&lower, opposite) && !negated(line, scan).ok()? && found.opposite.len() < 2 {
            found.opposite.push((source.path.clone(), number));
        }
    }
    if scoped_periods != caption_periods
        || found.denominators.is_empty() && found.inclusions.is_empty() && found.opposite.is_empty()
    {
        return None;
    }
    let text = render(&inputs.wording, read, &claims, &found, opposite)?;
    text.finish(evidence.verify_cited(root)?)
}

fn measure_text(text: &mut ClaimText, measure: &Measure) -> Option<()> {
    if !measure.sign.is_empty() {
        text.literal(measure.sign)?;
    }
    for (index, value) in measure.values.iter().enumerate() {
        if index > 0 {
            text.literal("–")?;
        }
        text.push(&render_token(TokenKind::Value, value)?)?;
    }
    text.literal(if measure.times { "×" } else { "%" })
}

fn render(
    wording: &Wording,
    read: &str,
    claims: &[Claim],
    found: &Found,
    opposite: &'static str,
) -> Option<ClaimText> {
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let cite = |text: &mut ClaimText, path: &str, line: u64| -> Option<()> {
        let anchor = LineAnchor {
            first: line,
            through: None,
            outside: false,
        };
        text.push(&render_citation(path, Some(anchor), style)?)
    };
    let mut t = ClaimText::new(wording.max_bytes);
    t.literal("Caption measures")?;
    if wording.prefix {
        t.literal(" (AIRK, read from the working folder)")?;
    }
    t.literal(": ")?;
    for (index, claim) in claims.iter().enumerate() {
        if index > 0 {
            t.literal("; ")?;
        }
        cite(&mut t, read, claim.line)?;
        t.literal(" ")?;
        for (n, measure) in claim.measures.iter().enumerate() {
            if n > 0 {
                t.literal(", ")?;
            }
            measure_text(&mut t, measure)?;
        }
        t.literal(" ")?;
        t.literal(claim.direction.0)?;
    }
    t.literal(".")?;
    for (items, what) in [
        (&found.denominators, "\n- Denominator: "),
        (&found.inclusions, "\n- Inclusion: "),
    ] {
        if items.is_empty() {
            continue;
        }
        t.literal(what)?;
        t.literal("the source states ")?;
        for (index, (word, path, line)) in items.iter().enumerate() {
            if index > 0 {
                t.literal(", ")?;
            }
            t.literal(word)?;
            t.literal(" (")?;
            cite(&mut t, path, *line)?;
            t.literal(")")?;
        }
        t.literal(".")?;
    }
    if !found.opposite.is_empty() {
        t.literal("\n- The source also says ")?;
        t.literal(opposite)?;
        t.literal(" at ")?;
        for (index, (path, line)) in found.opposite.iter().enumerate() {
            if index > 0 {
                t.literal(", ")?;
            }
            cite(&mut t, path, *line)?;
        }
        t.literal(".")?;
    }
    Some(t)
}

/// Current embedding-page candidates from a complete, scoped index reply.
pub(super) fn indexed_pages(
    reply: Value,
    read: &str,
    limit: usize,
    accepts_page: impl Fn(&str) -> bool,
    scan: &ScanBudget<'_>,
) -> Option<Vec<String>> {
    let typed = search::decode_reply(reply)?;
    let SearchCompleteness::Complete(found) = search::classify(&typed, SEARCH_LIMIT) else {
        return None;
    };
    if !typed.changed.is_empty() {
        return None;
    }
    let mut found_paths = BTreeSet::new();
    for item in scan.iter(&found.reply().results) {
        let item = item.ok()?;
        let path = item.path.as_str();
        if path != read && accepts_page(path) && safe_path(path) {
            if item.live != Live::Current
                || found_paths.len() == limit && !found_paths.contains(path)
            {
                return None;
            }
            found_paths.insert(path);
        }
    }
    scan.iter(found_paths)
        .map(|path| Some(path.ok()?.to_owned()))
        .collect()
}

fn relevant_read(returned: &[Observation]) -> Option<&Observation> {
    returned
        .iter()
        .take(32)
        .find(|o| (is_prose(&o.path) || is_svg(&o.path)) && safe_path(&o.path))
}

/// Verify the read's fingerprints without using raw lines as claim evidence.
pub(super) fn observed_lines(
    text: &str,
    path: &str,
    returned: &[Observation],
    scan: &ScanBudget<'_>,
) -> Option<BTreeSet<u32>> {
    let mut lines = Vec::new();
    scan.charge_bytes(text.len()).ok()?;
    for line in scan.iter(text.split('\n')) {
        if lines.len() == 4096 {
            return None;
        }
        lines.push(line.ok()?);
    }
    let mut numbers = BTreeSet::new();
    for item in scan.iter(returned) {
        let item = item.ok()?;
        if item.path != path {
            continue;
        }
        let first = item.first_line?;
        let last = item.last_line?;
        if first == 0
            || first > last
            || usize::try_from(last - first + 1).ok()? != item.line_sha256.len()
        {
            return None;
        }
        for pair in scan.iter((first..=last).zip(&item.line_sha256)) {
            let (number, hash) = pair.ok()?;
            let line = lines.get(number as usize - 1)?;
            scan.charge_bytes(line.len()).ok()?;
            if line_sha256(line) != *hash {
                return None;
            }
            numbers.insert(number);
        }
    }
    (!numbers.is_empty()).then_some(numbers)
}

/// Whether this event may start a check: the switch, an open request and a Markdown or SVG read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_caption_measures && requested && relevant_read(returned).is_some()
}

/// Keep N38's search and scan future off the shared hook dispatcher's stack (the C4 pattern).
#[inline(never)]
pub(in crate::service_runtime::agent_hooks) fn after_read<'a>(
    cx: &'a Context<'_>,
    index: &'a str,
    root: &'a str,
    returned: &'a [Observation],
    deadline: Instant,
) -> impl std::future::Future<Output = Option<anyhow::Result<HookReply>>> + 'a {
    Box::pin(resolve_after_read(cx, index, root, returned, deadline))
}

async fn resolve_after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::MeasureCaption, root)
            .filter(|slot| *slot.payload == TaskPayload::MeasureCaption);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, slot.is_some(), returned)
        {
            return None;
        }
        slot?.id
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
    let read = relevant_read(returned)?.path.clone();
    // An SVG's caption source is a Markdown file that embeds it; the index finds them by name.
    let embedding = if is_svg(&read) {
        let name = read.rsplit('/').next().unwrap_or(&read).to_owned();
        let mut arguments = Map::new();
        arguments.insert("query".into(), json!(name));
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
        Some(reply)
    } else {
        None
    };
    let (root_path, returned) = (PathBuf::from(root), returned.to_vec());
    let wording = cx.wording;
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |scan| {
            let embedding = match embedding {
                Some(reply) => indexed_pages(reply, &read, MAX_SOURCES, is_prose, scan)?,
                None => Vec::new(),
            };
            let inputs = Inputs {
                returned: &returned,
                embedding: &embedding,
                wording,
            };
            prepare(&root_path, &inputs, scan)
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"caption-measure/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("captions:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::MeasureCaption, root)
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

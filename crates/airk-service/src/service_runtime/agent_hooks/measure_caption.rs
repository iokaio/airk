// SPDX-License-Identifier: Apache-2.0
//! N38, decision A48: whether a visible caption keeps the measure, denominator and inclusion rule
//! of the source it cites, before a headline is published in a brief.
//!
//! After an explicit request to draft a brief, summary, announcement or slides for a named
//! audience and a completed read, the returned lines of the file read are scanned for a visible
//! measure claim: a percentage or multiplier (`40–65%`, `+800%`, `9×`) with a direction word
//! (`faster`, `slower`, `lower`, ...).
//!
//! - **Visible text.** A Markdown line with HTML comments removed, or the `<text>` contents of an
//!   SVG. SVG titles and `aria-label` values are not visible, and an SVG with any hidden, invisible
//!   or transparent element refuses. A Markdown caption must be exactly one claim line, so a
//!   qualifier on another claim never qualifies it; an SVG chart is one caption whose claims share
//!   one direction word.
//! - **Source.** A Markdown file linked from the claim line, or, for an SVG, a Markdown file that
//!   embeds it as an image and that a text search of the index returns for its file name; more
//!   than six candidates refuse rather than truncate.
//! - **Scope.** Source lines that state a claimed value with the same unit must all lie in one
//!   level-two section of one source. Only that section's prose and headings supply the
//!   denominator words (`mean`, `p95`, `per call`, ...), the inclusion words (`same machine`,
//!   `steady state`, `excluding`, ...) and the opposite direction word. A source or caption that
//!   marks itself internal or confidential, or a reporting period that differs between the caption
//!   and the source section, refuses.
//!
//! Output holds guarded paths and lines, the claim's numbers, those closed words, whether the
//! caption also states each, and any claimed value the cited source never states. It quotes no
//! prose. Without one supported claim, a scoped source and at least one source word or opposite
//! finding, nothing is delivered.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{has_term, heading};
use super::evidence::{Evidence, ReadLimits};
use super::render::{CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token};
use super::{Context, HookReason, HookReply, Wording, admit_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings, tools::FIND_SCHEMA};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use tokio::time::Instant;

const MAX_SOURCES: usize = 6;
/// Claim lines of one SVG caption; more is refused rather than cut.
const MAX_CLAIM_LINES: usize = 4;
const MAX_MEASURES: usize = 8;
const MAX_WORDS: usize = 6;
const SEARCH_LIMIT: usize = 32;
const READ_LIMITS: ReadLimits =
    ReadLimits { files: 1 + MAX_SOURCES, file_bytes: MAX_DOC_BYTES, total_bytes: 1024 * 1024 };
/// Lines scanned across all documents, and the bytes read.
const SCAN: ScanLimits = ScanLimits { matches: 256 * 1024, bytes: 1024 * 1024 };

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
/// Audience restrictions that make a source or caption ineligible for an external brief.
const RESTRICTED: [&str; 9] = [
    "internal only",
    "internal use only",
    "confidential",
    "do not share",
    "do not distribute",
    "not for publication",
    "not for external",
    "embargoed",
    "audience: internal",
];
const MONTHS: [&str; 11] = [
    "january", "february", "march", "april", "june", "july", "august", "september", "october", "november", "december",
];
/// SVG presentation that hides text from the rendered chart.
const HIDDEN_SVG: [&str; 8] = [
    "display=\"none\"",
    "display:none",
    "display: none",
    "visibility=\"hidden\"",
    "visibility:hidden",
    "visibility: hidden",
    "opacity=\"0\"",
    "fill-opacity=\"0\"",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Measure {
    sign: &'static str,
    /// The values a claim names: one, or the two ends of a range.
    values: Vec<String>,
    times: bool,
}

/// A bounded decimal number at `i`: at most nine integer and six fraction digits.
fn number_at(bytes: &[u8], mut i: usize) -> Option<(usize, usize)> {
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == start || i - start > 9 {
        return None;
    }
    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
        let fraction = i + 1;
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i - fraction > 6 {
            return None;
        }
    }
    Some((start, i))
}

/// Percentages and multipliers on one line: `40%`, `40–65%`, `+800%`, `9×`, `2x`.
fn measures(text: &str) -> Vec<Measure> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() && out.len() < MAX_MEASURES {
        let boundary = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.');
        let Some((start, end)) = number_at(bytes, i).filter(|_| boundary) else {
            i += 1;
            continue;
        };
        let mut values = vec![text[start..end].to_owned()];
        let mut j = end;
        let rest = &text[j..];
        for dash in ["–", "—", "-", " to "] {
            if let Some(after) = rest.strip_prefix(dash)
                && let Some((s, e)) = number_at(after.as_bytes(), 0)
            {
                values.push(after[s..e].to_owned());
                j += dash.len() + e;
                break;
            }
        }
        let tail = &text[j..];
        let (times, unit_len) = if tail.starts_with('%') {
            (false, 1)
        } else if tail.starts_with('×') {
            (true, '×'.len_utf8())
        } else if tail.starts_with('x') && !tail[1..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
            (true, 1)
        } else {
            i = end;
            continue;
        };
        let sign = if start > 0 && matches!(bytes[start - 1], b'+' | b'-') && (start < 2 || !bytes[start - 2].is_ascii_alphanumeric()) {
            if bytes[start - 1] == b'+' { "+" } else { "-" }
        } else {
            ""
        };
        out.push(Measure { sign, values, times });
        i = j + unit_len;
    }
    out
}

fn direction(text: &str) -> Option<(&'static str, &'static str)> {
    let lower = text.to_ascii_lowercase();
    DIRECTIONS.iter().copied().find(|(word, _)| has_term(&lower, word))
}

/// Lowercase text with hyphens between letters read as spaces, so `steady-state` is `steady state`.
fn normal(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    chars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let joined = *c == '-'
                && i > 0
                && chars[i - 1].is_ascii_alphabetic()
                && chars.get(i + 1).is_some_and(char::is_ascii_alphabetic);
            if joined { ' ' } else { *c }
        })
        .collect()
}

/// Reporting periods a line names: quarters, halves, fiscal years, calendar years and months.
fn periods(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    for word in lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        let quarter = word.len() == 2 && matches!(word.as_bytes()[0], b'q' | b'h') && word.as_bytes()[1].is_ascii_digit();
        let fiscal = word.strip_prefix("fy").is_some_and(|n| (2..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
        let year = word.len() == 4 && (word.starts_with("19") || word.starts_with("20")) && word.bytes().all(|b| b.is_ascii_digit());
        if (quarter || fiscal || year || MONTHS.contains(&word)) && !out.iter().any(|w| w == word) {
            out.push(word.to_owned());
        }
    }
    out.sort();
    out
}

fn restricted(text: &str) -> bool {
    let lower = normal(text);
    RESTRICTED.iter().any(|word| lower.contains(word))
}

/// Visible text of one SVG line: the contents of `<text>` and `<tspan>` elements, inner tags
/// removed. Titles and `aria-label` values are accessible names, not visible text.
fn svg_visible(line: &str) -> String {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find("<text") {
        let after = &rest[open + 5..];
        if !after.starts_with([' ', '>', '\t']) {
            rest = after;
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        let body = &after[gt + 1..];
        let Some(close) = body.find("</text>") else { break };
        let mut text = String::new();
        let mut inside = false;
        for c in body[..close].chars() {
            match c {
                '<' => inside = true,
                '>' => inside = false,
                _ if !inside => text.push(c),
                _ => {}
            }
        }
        out.push(text);
        rest = &body[close..];
    }
    out.join(" ")
}

fn is_svg(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".svg")
}

/// A relative link target resolved against `dir`, without an anchor; `None` for anything else.
pub(super) fn resolve(dir: &str, target: &str) -> Option<String> {
    let target = target.split(['#', '?']).next()?.trim();
    if target.is_empty() || target.contains("://") || target.starts_with('/') || target.starts_with("mailto:") {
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

/// Markdown link targets on a line, `](target)`, with whether each is an image (`![...](...)`).
fn links(line: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = line[from..].find("](") {
        let at = from + at;
        let body = &line[at + 2..];
        let Some(end) = body.find(')') else { break };
        let image = line[..at].rfind('[').is_some_and(|open| open > 0 && line.as_bytes()[open - 1] == b'!');
        out.push((body[..end].split_whitespace().next().unwrap_or(""), image));
        from = at + 2 + end;
    }
    out
}

/// `<img ... src="...">` targets on a line.
fn img_sources(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("<img") {
        let tag = &rest[at..];
        let end = tag.find('>').unwrap_or(tag.len());
        if let Some(src) = tag[..end].find("src=\"") {
            let value = &tag[src + 5..end];
            out.push(value.split('"').next().unwrap_or(""));
        }
        rest = &tag[end..];
    }
    out
}

pub(super) fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Markdown lines outside fences with HTML comments removed (a comment may span lines).
fn markdown_lines(text: &str) -> Vec<(u32, String)> {
    let mut fenced = false;
    let mut comment = false;
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if !comment && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut visible = String::new();
        let mut rest = line;
        loop {
            if comment {
                let Some(end) = rest.find("-->") else { break };
                rest = &rest[end + 3..];
                comment = false;
            }
            match rest.find("<!--") {
                Some(open) => {
                    visible.push_str(&rest[..open]);
                    rest = &rest[open + 4..];
                    comment = true;
                }
                None => {
                    visible.push_str(rest);
                    break;
                }
            }
        }
        out.push((index as u32 + 1, visible));
    }
    out
}

struct Claim {
    line: u64,
    measures: Vec<Measure>,
    direction: (&'static str, &'static str),
}

#[derive(Default)]
struct Found {
    /// Reported word, path and line of its first occurrence in the scoped section.
    denominators: Vec<(&'static str, String, u64)>,
    inclusions: Vec<(&'static str, String, u64)>,
    opposite: Vec<(String, u64)>,
}

/// One source split into level-two sections: each line with its section index.
struct Source {
    path: String,
    lines: Vec<(u32, String, usize, bool)>,
}

impl Source {
    fn new(path: String, text: &str) -> Self {
        let mut section = 0;
        let lines = markdown_lines(text)
            .into_iter()
            .map(|(number, line)| {
                if heading(line.trim()).is_some_and(|(level, _)| level <= 2) {
                    section += 1;
                }
                let table = line.trim_start().starts_with('|');
                (number, line, section, table)
            })
            .collect();
        Self { path, lines }
    }
}

fn read_markdown(evidence: &mut Evidence<'_>, scan: &ScanBudget<'_>, path: &str) -> Option<String> {
    let text = evidence.load(path).ok()??;
    scan.charge_bytes(text.len()).ok()?;
    Some(text)
}

struct Inputs<'a> {
    returned: &'a [Observation],
    embedding: &'a [String],
    wording: Wording,
}

fn prepare(root: &Path, inputs: &Inputs<'_>, scan: &ScanBudget<'_>) -> Option<VerifiedFact> {
    let mut evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let returned = inputs.returned;
    let read = returned.iter().find(|o| (is_prose(&o.path) || is_svg(&o.path)) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == read).cloned().collect();
    let text = read_markdown(&mut evidence, scan, &read)?;
    let seen = generated::observed_lines(&text, &observed)?;
    let svg = is_svg(&read);
    if restricted(&text) || svg && HIDDEN_SVG.iter().any(|marker| text.to_ascii_lowercase().contains(marker)) {
        return None;
    }
    let lines: Vec<(u32, String)> = if svg {
        text.lines().enumerate().map(|(index, line)| (index as u32 + 1, svg_visible(line))).collect()
    } else {
        markdown_lines(&text)
    };
    let mut claims = Vec::new();
    let mut caption = String::new();
    let mut linked: Vec<String> = Vec::new();
    for item in scan.iter(&lines) {
        let (number, visible) = item.ok()?;
        if !seen.contains(number) || visible.trim().is_empty() {
            continue;
        }
        let found = measures(visible);
        let claim = (!found.is_empty()).then(|| direction(visible)).flatten();
        if svg {
            caption.push(' ');
            caption.push_str(visible);
        }
        let Some(direction) = claim else { continue };
        if !svg {
            // A Markdown caption is the one claim line; another claim's words never qualify it.
            caption = visible.clone();
            for (target, image) in links(visible) {
                if let Some(path) = resolve(dir_of(&read), target)
                    && !image
                    && is_prose(&path)
                    && !linked.contains(&path)
                {
                    linked.push(path);
                }
            }
        }
        claims.push(Claim { line: u64::from(*number), measures: found, direction });
    }
    let limit = if svg { MAX_CLAIM_LINES } else { 1 };
    if claims.is_empty() || claims.len() > limit || claims.iter().any(|c| c.direction != claims[0].direction) {
        return None;
    }
    // The sources: linked Markdown for a Markdown claim, embedding Markdown for an SVG.
    let candidates: &[String] = if svg { inputs.embedding } else { &linked };
    if candidates.len() > MAX_SOURCES {
        return None;
    }
    let mut sources: Vec<Source> = Vec::new();
    for path in candidates {
        if path == &read || !is_prose(path) || !safe_path(path) {
            continue;
        }
        let source = read_markdown(&mut evidence, scan, path)?;
        if restricted(&source) {
            return None;
        }
        let parsed = Source::new(path.clone(), &source);
        if svg
            && !parsed.lines.iter().any(|(_, line, ..)| {
                links(line).iter().any(|(t, image)| *image && resolve(dir_of(path), t).as_deref() == Some(read.as_str()))
                    || img_sources(line).iter().any(|t| resolve(dir_of(path), t).as_deref() == Some(read.as_str()))
            })
        {
            continue;
        }
        sources.push(parsed);
    }
    // The one section of one source that states the claimed values.
    let mut scope: Option<(usize, usize)> = None;
    let mut missing: Vec<(&Measure, &String)> = Vec::new();
    for measure in claims.iter().flat_map(|c| &c.measures) {
        for value in &measure.values {
            let mut found = false;
            for (index, source) in sources.iter().enumerate() {
                for item in scan.iter(&source.lines) {
                    let (_, line, section, _) = item.ok()?;
                    let states = measures(line).iter().any(|m| m.times == measure.times && m.sign == measure.sign && m.values.contains(value));
                    if !states {
                        continue;
                    }
                    found = true;
                    if scope.is_some_and(|known| known != (index, *section)) {
                        return None;
                    }
                    scope = Some((index, *section));
                }
            }
            if !found && !missing.iter().any(|(m, v)| m.times == measure.times && *v == value) {
                missing.push((measure, value));
            }
        }
    }
    let (source_index, section) = scope?;
    let source = &sources[source_index];
    let caption = normal(&caption);
    let opposite = claims[0].direction.1;
    let mut found = Found::default();
    let mut source_periods: Vec<String> = Vec::new();
    for item in scan.iter(&source.lines) {
        let (number, line, in_section, table) = item.ok()?;
        if *in_section != section || *table {
            continue;
        }
        let lower = normal(line);
        let number = u64::from(*number);
        for period in periods(line) {
            if !source_periods.contains(&period) {
                source_periods.push(period);
            }
        }
        for (word, name) in DENOMINATORS {
            if has_term(&lower, word) && !found.denominators.iter().any(|(n, ..)| *n == name) {
                found.denominators.push((name, source.path.clone(), number));
            }
        }
        for word in INCLUSIONS {
            if has_term(&lower, word) && !found.inclusions.iter().any(|(n, ..)| *n == word) {
                found.inclusions.push((word, source.path.clone(), number));
            }
        }
        if has_term(&lower, opposite) && found.opposite.len() < 2 {
            found.opposite.push((source.path.clone(), number));
        }
    }
    source_periods.sort();
    if source_periods != periods(&caption) {
        return None;
    }
    found.denominators.truncate(MAX_WORDS);
    found.inclusions.truncate(MAX_WORDS);
    if found.denominators.is_empty() && found.inclusions.is_empty() && found.opposite.is_empty() {
        return None;
    }
    let text = render(&inputs.wording, &read, &claims, &caption, &found, opposite, &missing)?;
    text.finish(evidence.verify_cited(root)?)
}

fn measure_text(text: &mut FactText, measure: &Measure) -> Option<()> {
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
    caption: &str,
    found: &Found,
    opposite: &'static str,
    missing: &[(&Measure, &String)],
) -> Option<FactText> {
    let style = if wording.wiki { CitationStyle::Wiki } else { CitationStyle::Code };
    let cite = |text: &mut FactText, path: &str, line: u64| -> Option<()> {
        let anchor = LineAnchor { first: line, through: None, outside: false };
        text.push(&render_citation(path, Some(anchor), style)?)
    };
    let states = |word: &str| has_term(caption, word) || DENOMINATORS.iter().any(|(w, n)| *n == word && has_term(caption, w));
    let mut t = FactText::new(wording.max_bytes);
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
    for (items, what) in [(&found.denominators, "\n- Denominator: "), (&found.inclusions, "\n- Inclusion: ")] {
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
        let stated: Vec<&'static str> = items.iter().map(|(word, ..)| *word).filter(|word| states(word)).collect();
        match stated.as_slice() {
            [] => t.literal("; the caption states none of them.")?,
            all if all.len() == items.len() => t.literal("; the caption states all of them.")?,
            some => {
                t.literal("; the caption states only ")?;
                for (index, word) in some.iter().enumerate() {
                    if index > 0 {
                        t.literal(", ")?;
                    }
                    t.literal(word)?;
                }
                t.literal(".")?;
            }
        }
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
        t.literal(if has_term(caption, opposite) { "; the caption states it too." } else { "; the caption does not." })?;
    }
    if !missing.is_empty() {
        t.literal("\n- Not found in the cited source: ")?;
        for (index, (measure, value)) in missing.iter().enumerate() {
            if index > 0 {
                t.literal(", ")?;
            }
            t.push(&render_token(TokenKind::Value, value)?)?;
            t.literal(if measure.times { "×" } else { "%" })?;
        }
        t.literal(".")?;
    }
    Some(t)
}

/// The Markdown files, other than the one read, that a text search of the index returned. No
/// hit is dropped; too many refuse later.
fn indexed_markdown(reply: &Value, read: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for path in reply
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("path")?.as_str())
    {
        if path != read && is_prose(path) && safe_path(path) && !found.iter().any(|known| known == path) {
            found.push(path.to_owned());
        }
    }
    found
}

/// Whether this event may start a check: the switch, an open request and a Markdown or SVG read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_caption_measures
        && requested
        && returned.iter().any(|o| (is_prose(&o.path) || is_svg(&o.path)) && safe_path(&o.path))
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
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::MeasureCaption, root)
            .filter(|slot| *slot.payload == TaskPayload::MeasureCaption);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, slot.is_some(), returned) {
            return None;
        }
        slot?.id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, super::budget::FALLBACK_RESERVE) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let read = returned.iter().find(|o| (is_prose(&o.path) || is_svg(&o.path)) && safe_path(&o.path))?.path.clone();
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
        let Ok(Some(response)) = job.search(Box::pin(read_within(cx, index, "airk_find_code", arguments, remaining))).await else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        let Some(reply) = tool_reply(&response, FIND_SCHEMA) else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        indexed_markdown(&reply, &read)
    } else {
        Vec::new()
    };
    let (root_path, returned) = (PathBuf::from(root), returned.to_vec());
    let wording = cx.wording;
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |scan| {
            let inputs = Inputs { returned: &returned, embedding: &embedding, wording };
            prepare(&root_path, &inputs, scan)
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"caption-measure/2",
        &[index.as_bytes(), fact.root().as_os_str().as_encoded_bytes(), fact.text().as_bytes()],
    );
    let id = format!("captions:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::MeasureCaption, root).is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late { HookReply::nothing(HookReason::NothingToAdd) } else { reply }))
}

#[cfg(test)]
mod tests;

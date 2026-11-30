// SPDX-License-Identifier: Apache-2.0
//! N38, decision A48: whether a visible caption keeps the measure, denominator and inclusion rule
//! of the source it cites, before a headline is published in a brief.
//!
//! After an explicit request to draft a brief, summary, announcement or slides for a named
//! audience and a completed read, the returned lines of the file read are scanned for a visible
//! measure claim: a percentage or multiplier (`40–65%`, `+800%`, `−20%`, `9×`) with exactly one
//! direction word (`faster`, `slower`, `lower`, ...) and no negation.
//!
//! - **Visible text.** A Markdown line outside fences (matched to the opener's character and
//!   length) with HTML comments removed, or the `<text>` contents of an SVG. A claim line with a
//!   code span or hiding markup refuses. SVG titles and `aria-label` values are not visible, and
//!   an SVG with any hidden, transparent, commented or definition-only content refuses. A
//!   Markdown caption must be exactly one claim line; an SVG chart is one caption whose claims
//!   share one direction word.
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
//! Output holds guarded paths and lines, the claim's signed numbers, those closed words, whether
//! the caption also states each, and any claimed value the cited source never states. It quotes
//! no prose. Without one supported claim, a scoped source and at least one source word or
//! opposite finding, nothing is delivered.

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
/// Measures one line may hold; more refuses rather than silently dropping one.
const MAX_MEASURES: usize = 8;
const MAX_WORDS: usize = 6;
const SEARCH_LIMIT: usize = 32;
/// Bytes of one line scanned between cancellation checks.
const CHECK_BYTES: usize = 1024;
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
const NEGATIONS: [&str; 16] = [
    "not", "never", "no", "none", "nor", "without", "isn't", "aren't", "wasn't", "weren't", "don't", "doesn't",
    "didn't", "cannot", "can't", "won't",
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
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november",
    "december",
];
/// Period words the hook cannot resolve to a calendar period.
const VAGUE_PERIODS: [&str; 10] =
    ["quarter", "quarterly", "month", "monthly", "weekly", "ytd", "mtd", "qtd", "yesterday", "fortnight"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Measure {
    sign: &'static str,
    /// The values a claim names: one, or the two ends of a range.
    values: Vec<String>,
    times: bool,
}

/// The digit run starting at `i`, consumed once; `None` when it holds more than nine integer or
/// six fraction digits.
fn number_at(bytes: &[u8], i: usize) -> (usize, Option<usize>) {
    let mut end = i;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    let integer = end - i;
    if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
        let fraction = end + 1;
        end = fraction;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end - fraction > 6 {
            return (end, None);
        }
    }
    (end, (integer > 0 && integer <= 9).then_some(end))
}

/// Percentages and multipliers on one line: `40%`, `40–65%`, `+800%`, `−20%`, `9×`, `2x`. Every
/// digit run is read once; cancellation is checked inside long lines and each measure is charged.
/// `Err` when the line holds more measures than the bound or the scan is stopped.
fn measures(text: &str, scan: &ScanBudget<'_>) -> Result<Vec<Measure>, ()> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut checked = 0;
    while i < bytes.len() {
        if i >= checked + CHECK_BYTES {
            scan.token().checkpoint().map_err(|_| ())?;
            checked = i;
        }
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let boundary = start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.');
        let (run_end, valid) = number_at(bytes, start);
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
                && let (_, Some(e)) = number_at(after.as_bytes(), 0)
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
        } else if tail.starts_with('x') && !tail[1..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
            (true, 1)
        } else {
            i = j.max(start + 1);
            continue;
        };
        let before = &text[..start];
        let signed_by = |marker: &str| {
            before.strip_suffix(marker).is_some_and(|head| !head.ends_with(|c: char| c.is_ascii_alphanumeric()))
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
        out.push(Measure { sign, values, times });
        i = j + unit_len;
    }
    Ok(out)
}

fn words_of(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .replace(['’', '‘'], "'")
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn negated(text: &str) -> bool {
    words_of(text).iter().any(|w| NEGATIONS.contains(&w.as_str()))
}

/// The one direction word of a claim, or `Err` when it names several.
fn direction(text: &str) -> Result<Option<(&'static str, &'static str)>, ()> {
    let lower = text.to_ascii_lowercase();
    let found: Vec<(&'static str, &'static str)> = DIRECTIONS.iter().copied().filter(|(word, _)| has_term(&lower, word)).collect();
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(*one)),
        _ => Err(()),
    }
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

fn year(word: &str) -> bool {
    word.len() == 4 && (word.starts_with("19") || word.starts_with("20")) && word.bytes().all(|b| b.is_ascii_digit())
}

/// Reporting periods a text names, a month, quarter or half joined to the year that follows it;
/// `Err` for a period word the hook cannot resolve.
fn periods(text: &str) -> Result<Vec<String>, ()> {
    let original: Vec<&str> = text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let words: Vec<String> = original.iter().map(|w| w.to_ascii_lowercase()).collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = words[i].as_str();
        if VAGUE_PERIODS.contains(&word) {
            return Err(());
        }
        // "may" is a month only when capitalized and followed by a day or year.
        let month = MONTHS.contains(&word)
            && (word != "may" || original[i] == "May" && words.get(i + 1).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())));
        let part = word.len() == 2 && matches!(word.as_bytes()[0], b'q' | b'h') && word.as_bytes()[1].is_ascii_digit();
        let fiscal = word.strip_prefix("fy").is_some_and(|n| (2..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
        let period = if month || part {
            match words.get(i + 1).filter(|next| year(next)) {
                Some(next) => {
                    i += 1;
                    format!("{word} {next}")
                }
                None => word.to_owned(),
            }
        } else if fiscal || year(word) {
            word.to_owned()
        } else {
            i += 1;
            continue;
        };
        if !out.contains(&period) {
            out.push(period);
        }
        i += 1;
    }
    out.sort();
    Ok(out)
}

/// A document marked restricted: a restriction phrase, a restricted heading, or front matter
/// whose audience is not public or that cannot be read with certainty.
fn restricted(text: &str) -> bool {
    let lower = normal(text);
    if RESTRICTED.iter().any(|word| lower.contains(word)) || text.starts_with('\u{feff}') {
        return true;
    }
    let mut lines = text.lines();
    if lines.next().map(str::trim) == Some("---") {
        let mut closed = false;
        for line in lines.by_ref().take(64) {
            let line = line.trim();
            if line == "---" {
                closed = true;
                break;
            }
            let lower = line.to_ascii_lowercase();
            if !lower.contains("audience") {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else { return true };
            let key = key.trim().trim_matches(['"', '\'']);
            let value = value.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
            if !key.eq_ignore_ascii_case("audience") || !matches!(value.as_str(), "public" | "external" | "customers") {
                return true;
            }
        }
        if !closed {
            return true;
        }
    }
    text.lines().any(|line| {
        heading(line.trim()).is_some_and(|(_, title)| words_of(title).iter().any(|w| RESTRICTED_HEADINGS.contains(&w.as_str())))
    })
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

/// Whether an SVG may hide or omit part of its text: hidden or invisible presentation in any
/// spelling, transparency, comments, or definition-only containers.
fn svg_hides_text(text: &str) -> bool {
    let compact: String = text.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'')).collect();
    if ["display:none", "display=none", "visibility:hidden", "visibility=hidden", "visibility:collapse", "visibility=collapse", "aria-hidden", "<!--", "<defs", "<symbol", "<mask", "<clippath", "<pattern", "<switch", "<foreignobject", "<style", "<script"]
        .iter()
        .any(|marker| compact.contains(marker))
    {
        return true;
    }
    let spaced = text.to_ascii_lowercase();
    if spaced.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).any(|w| w == "hidden") {
        return true;
    }
    // Any opacity of zero, as an attribute or a style property.
    let mut from = 0;
    while let Some(at) = compact[from..].find("opacity") {
        let value = &compact[from + at + 7..];
        from += at + 7;
        let Some(value) = value.strip_prefix([':', '=']) else { continue };
        let number: String = value.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if number.parse::<f64>().is_ok_and(|n| n <= 0.0) {
            return true;
        }
    }
    false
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

/// The fence a line opens: its character and length.
fn fence_of(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let first = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = trimmed.chars().take_while(|c| *c == first).count();
    (count >= 3).then_some((first, count))
}

/// Markdown lines outside fences with HTML comments removed (a comment may span lines). A fence
/// closes only on the opener's character with at least its length and nothing after it.
fn markdown_lines(text: &str) -> Vec<(u32, String)> {
    let mut fence: Option<(char, usize)> = None;
    let mut comment = false;
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if !comment {
            match (fence, fence_of(line)) {
                (None, Some(open)) => {
                    fence = Some(open);
                    continue;
                }
                (Some((c, n)), Some((close, m))) if close == c && m >= n && line.trim().chars().all(|x| x == c) => {
                    fence = None;
                    continue;
                }
                (Some(_), _) => continue,
                (None, None) => {}
            }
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

/// Markup in a Markdown claim line that can hide or misrepresent the caption: a code span or a
/// hiding attribute or style.
fn hiding_markup(line: &str) -> bool {
    let compact: String = line.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'')).collect();
    line.contains('`')
        || ["aria-hidden", "display:none", "display=none", "visibility:hidden", "visibility=hidden"].iter().any(|m| compact.contains(m))
        || line.to_ascii_lowercase().split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).any(|w| w == "hidden")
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
    fn new(path: String, fragment: Option<String>, text: &str) -> Self {
        let mut section = 0;
        let mut headings = Vec::new();
        let lines = markdown_lines(text)
            .into_iter()
            .map(|(number, line)| {
                if let Some((level, title)) = heading(line.trim()) {
                    if level <= 2 {
                        section += 1;
                    }
                    headings.push((number, level, slug(title)));
                }
                let table = line.trim_start().starts_with('|');
                (number, line, section, table)
            })
            .collect();
        Self { path, fragment, lines, headings }
    }

    /// The line range a fragment names: its heading to the next heading of the same or a higher
    /// level. `None` for a fragment that names no heading or names several.
    fn fragment_range(&self, fragment: &str) -> Option<(u32, u32)> {
        let mut matching = self.headings.iter().filter(|(_, _, slug)| slug == fragment);
        let (start, level, _) = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        let end = self.headings.iter().find(|(line, l, _)| line > start && l <= level).map_or(u32::MAX, |(line, ..)| *line);
        Some((*start, end))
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

/// The scope that supplies qualifiers: a fragment's line range, or a level-two section.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Range(usize, u32, u32),
    Section(usize, usize),
}

fn prepare(root: &Path, inputs: &Inputs<'_>, scan: &ScanBudget<'_>) -> Option<VerifiedFact> {
    let mut evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let returned = inputs.returned;
    let read = returned.iter().find(|o| (is_prose(&o.path) || is_svg(&o.path)) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == read).cloned().collect();
    let text = read_markdown(&mut evidence, scan, &read)?;
    let seen = generated::observed_lines(&text, &observed)?;
    let svg = is_svg(&read);
    if restricted(&text) || svg && svg_hides_text(&text) {
        return None;
    }
    let lines: Vec<(u32, String)> = if svg {
        text.lines().enumerate().map(|(index, line)| (index as u32 + 1, svg_visible(line))).collect()
    } else {
        markdown_lines(&text)
    };
    let mut claims = Vec::new();
    let mut caption = String::new();
    let mut linked: Vec<(String, Option<String>)> = Vec::new();
    for item in scan.iter(&lines) {
        let (number, visible) = item.ok()?;
        if !seen.contains(number) || visible.trim().is_empty() {
            continue;
        }
        let found = measures(visible, scan).ok()?;
        if svg {
            caption.push(' ');
            caption.push_str(visible);
        }
        if found.is_empty() {
            continue;
        }
        let Some(direction) = direction(visible).ok()? else { continue };
        // A negated or hidden claim is never restated as a measure.
        if negated(visible) || !svg && hiding_markup(visible) {
            return None;
        }
        if !svg {
            // A Markdown caption is the one claim line; another claim's words never qualify it.
            caption = visible.clone();
            for (target, image) in links(visible) {
                if let Some(path) = resolve(dir_of(&read), target)
                    && !image
                    && is_prose(&path)
                {
                    let fragment = fragment(target);
                    match linked.iter().find(|(known, _)| *known == path) {
                        Some((_, known)) if *known != fragment => return None,
                        Some(_) => {}
                        None => linked.push((path, fragment)),
                    }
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
    let candidates: Vec<(String, Option<String>)> =
        if svg { inputs.embedding.iter().map(|p| (p.clone(), None)).collect() } else { linked };
    if candidates.len() > MAX_SOURCES {
        return None;
    }
    let mut sources: Vec<Source> = Vec::new();
    for (path, fragment) in candidates {
        if path == read || !is_prose(&path) || !safe_path(&path) {
            continue;
        }
        let source = read_markdown(&mut evidence, scan, &path)?;
        if restricted(&source) {
            return None;
        }
        let parsed = Source::new(path.clone(), fragment, &source);
        if svg
            && !parsed.lines.iter().any(|(_, line, ..)| {
                links(line).iter().any(|(t, image)| *image && resolve(dir_of(&path), t).as_deref() == Some(read.as_str()))
                    || img_sources(line).iter().any(|t| resolve(dir_of(&path), t).as_deref() == Some(read.as_str()))
            })
        {
            continue;
        }
        sources.push(parsed);
    }
    // The scope that states the claimed values: a cited fragment, or one section of one source.
    let mut scope: Option<Scope> = None;
    let mut missing: Vec<(&Measure, &String)> = Vec::new();
    for measure in claims.iter().flat_map(|c| &c.measures) {
        for value in &measure.values {
            let mut found = false;
            for (index, source) in sources.iter().enumerate() {
                let range = match &source.fragment {
                    Some(fragment) => Some(source.fragment_range(fragment)?),
                    None => None,
                };
                for item in scan.iter(&source.lines) {
                    let (number, line, section, _) = item.ok()?;
                    let states = measures(line, scan)
                        .ok()?
                        .iter()
                        .any(|m| m.times == measure.times && m.sign == measure.sign && m.values.contains(value));
                    if !states {
                        continue;
                    }
                    let here = match range {
                        Some((start, end)) if (start..end).contains(number) => Scope::Range(index, start, end),
                        Some(_) => continue,
                        None => Scope::Section(index, *section),
                    };
                    found = true;
                    if scope.is_some_and(|known| known != here) {
                        return None;
                    }
                    scope = Some(here);
                }
            }
            if !found && !missing.iter().any(|(m, v)| m.times == measure.times && m.sign == measure.sign && *v == value) {
                missing.push((measure, value));
            }
        }
    }
    let scope = scope?;
    let source = match scope {
        Scope::Range(index, ..) | Scope::Section(index, _) => &sources[index],
    };
    let caption = normal(&caption);
    let opposite = claims[0].direction.1;
    let mut found = Found::default();
    let mut scoped = String::new();
    for item in scan.iter(&source.lines) {
        let (number, line, in_section, table) = item.ok()?;
        let inside = match scope {
            Scope::Range(_, start, end) => (start..end).contains(number),
            Scope::Section(_, section) => *in_section == section,
        };
        if !inside || *table {
            continue;
        }
        scoped.push(' ');
        scoped.push_str(line);
        let lower = normal(line);
        let number = u64::from(*number);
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
        if has_term(&lower, opposite) && !negated(line) && found.opposite.len() < 2 {
            found.opposite.push((source.path.clone(), number));
        }
    }
    if periods(&scoped).ok()? != periods(&caption).ok()? {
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
            if !measure.sign.is_empty() {
                t.literal(measure.sign)?;
            }
            t.push(&render_token(TokenKind::Value, value)?)?;
            t.literal(if measure.times { "×" } else { "%" })?;
        }
        t.literal(".")?;
    }
    Some(t)
}

/// Whether a find reply listed every match: nothing dropped, no limit reached, and the total
/// equal to the results returned.
pub(super) fn complete_reply(reply: &Value) -> bool {
    let results = reply.get("results").and_then(Value::as_array).map_or(0, Vec::len);
    reply.get("dropped").and_then(Value::as_u64) == Some(0)
        && reply.get("limit_reached").is_none_or(Value::is_null)
        && reply.get("total").and_then(Value::as_u64) == Some(results as u64)
}

/// The Markdown files, other than the one read, that a complete text search of the index
/// returned. No hit is dropped; too many refuse later.
fn indexed_markdown(reply: &Value, read: &str) -> Option<Vec<String>> {
    if !complete_reply(reply) {
        return None;
    }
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
    Some(found)
}

/// Whether this event may start a check: the switch, an open request and a Markdown or SVG read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_caption_measures
        && requested
        && returned.iter().any(|o| (is_prose(&o.path) || is_svg(&o.path)) && safe_path(&o.path))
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
        let Some(pages) = indexed_markdown(&reply, &read) else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        pages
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

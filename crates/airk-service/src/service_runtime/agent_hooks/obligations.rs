// SPDX-License-Identifier: Apache-2.0
//! N34, decision A33: bind each obligation of a policy or inventory to its exceptions and evidence.
//!
//! After an explicit `audit_requirement` request and a completed read of a Markdown document, the
//! lines of the returned span are scanned mechanically for:
//!
//! - obligations: operative prose with `MUST`, `SHALL` or `REQUIRED` in capitals (so also `MUST
//!   NOT`), outside code fences, inline code, quotes, block quotes, comments and templates, with
//!   any requirement identifier token (`R-12`, `SEC-3`, `REQ-AUTH`) on the line or in the nearest
//!   heading of its section;
//! - exceptions: operative prose with an exception cue (except, exception, waiver, exempt) that is
//!   not negated ("no waiver", "does not have a waiver", "exceptions: none"). An exception on an
//!   obligation's line belongs to it; one that names requirement identifiers belongs to those
//!   obligations; any other belongs to the single obligation of its paragraph or, failing that,
//!   of its section. An exception that could belong to several obligations delivers nothing;
//! - expiry: a date after an expiry cue (`until`, `expires`, `expiry`, `through`) in ISO,
//!   `20 Nov 2026` or `Nov 20, 2026` form. A bare ISO date counts only when no approval or
//!   grant wording sits beside it; an expiry cue without a date, or conflicting dates, means
//!   "no expiry stated";
//! - evidence: relative links, or backticked paths, on the obligation line or the line after it
//!   in the same paragraph. Each is opened through the rooted reader, exactly as resolved. A
//!   backticked path that exists both from the folder root and from the document folder is
//!   ambiguous and delivers nothing.
//!
//! Today's date comes from the service clock. An exception dated before today is "expired"; a
//! later or equal date is "in force until <date>". The nearest N19 status marker and "Open
//! questions" label of the obligation are reported with it.
//!
//! Output holds identifiers, paths, lines, dates and closed words, never obligation prose. It says
//! that an expired exception or missing evidence cannot close the obligation. A document with no
//! obligation, an unreadable or stale file, a credential-like token or any bound exceeded delivers
//! nothing. Whether a control actually observes an obligation stays with a person.
//!
//! Recorded exception: only Markdown documents are read, and conditions other than calendar dates
//! are not interpreted.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{Markers, heading, nearest, statuses};
use super::evidence::{Evidence, ReadFailure, ReadLimits};
use super::render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token};
use super::{Context, HookReason, HookReply, admit_after_read, generated};
use airk_core::agent_assist::{
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;
use tokio::time::Instant;

const MAX_OBLIGATIONS: usize = 8;
const MAX_EXCEPTIONS: usize = 3;
const MAX_EVIDENCE: usize = 6;
const MAX_LINES: usize = 60_000;
const SCAN: ScanLimits = ScanLimits { matches: MAX_LINES + 512, bytes: 4 * 1024 * 1024 };
const READS: ReadLimits = ReadLimits {
    files: 1 + MAX_OBLIGATIONS * MAX_EVIDENCE * 2,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: 2 * 1024 * 1024,
};
const KEYWORDS: [&str; 3] = ["MUST", "SHALL", "REQUIRED"];
const EXCEPTION_CUES: [&str; 9] = [
    "except", "exception", "exceptions", "exempt", "exempted", "exemption", "exemptions", "waiver",
    "waivers",
];
const NEGATIONS: [&str; 6] = ["no", "not", "without", "never", "nor", "cannot"];
const EXPIRY_CUES: [&str; 6] = ["until", "till", "through", "expires", "expiry", "expiration"];
const GRANT_WORDS: [&str; 20] = [
    "approved", "granted", "signed", "reviewed", "recorded", "added", "created", "opened", "dated",
    "since", "from", "effective", "accepted", "decided", "requested", "filed", "issued", "updated",
    "on", "logged",
];
const NOT_IDENTIFIERS: [&str; 10] = ["SHA", "UTF", "ISO", "MD", "RFC", "CVE", "TLS", "AES", "RSA", "USB"];
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

type Day = (u32, u32, u32);

/// The calendar day of a Unix time in seconds.
pub(super) fn day_of(seconds: u64) -> Day {
    let z = i64::try_from(seconds / 86_400).unwrap_or(0) + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (u32::try_from(year).unwrap_or(0), month as u32, day as u32)
}

fn show(day: Day) -> String {
    format!("{:04}-{:02}-{:02}", day.0, day.1, day.2)
}

fn valid(day: Day) -> Option<Day> {
    let (year, month, date) = day;
    let long = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    };
    ((1900..=2999).contains(&year) && (1..=long).contains(&date)).then_some(day)
}

fn number(token: &str, digits: std::ops::RangeInclusive<usize>) -> Option<u32> {
    (digits.contains(&token.len()) && token.bytes().all(|b| b.is_ascii_digit()))
        .then(|| token.parse().ok())
        .flatten()
}

fn iso(token: &str) -> Option<Day> {
    let bytes = token.as_bytes();
    (bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-').then(|| {
        valid((number(&token[..4], 4..=4)?, number(&token[5..7], 2..=2)?, number(&token[8..], 2..=2)?))
    })?
}

fn month_of(token: &str) -> Option<u32> {
    let lower = token.to_ascii_lowercase();
    (lower.len() >= 3 && lower.bytes().all(|b| b.is_ascii_lowercase()))
        .then(|| MONTHS.iter().position(|m| lower.starts_with(m)).map(|at| at as u32 + 1))
        .flatten()
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",.;:()[]*_`\"'".contains(c)))
        .filter(|w| !w.is_empty())
        .collect()
}

/// A date at the start of `tokens`: `2026-12-31`, `31 Dec 2026` or `Dec 31, 2026`.
fn date_at(tokens: &[&str]) -> Option<Day> {
    let first = *tokens.first()?;
    if let Some(day) = iso(first) {
        return Some(day);
    }
    let (second, third) = (tokens.get(1)?, tokens.get(2)?);
    if let (Some(date), Some(month), Some(year)) = (number(first, 1..=2), month_of(second), number(third, 4..=4)) {
        return valid((year, month, date));
    }
    valid((number(third, 4..=4)?, month_of(first)?, number(second, 1..=2)?))
}

/// The expiry of one exception line. A date after an expiry cue is the expiry; an undated cue or
/// conflicting dates leave it unstated. A bare ISO date counts only beside no approval or grant
/// wording, so an approval date is never reported as an expiry.
fn expiry(line: &str) -> Option<Day> {
    let tokens = words(line);
    let (mut dated, mut undated) = (BTreeSet::new(), 0usize);
    for (at, token) in tokens.iter().enumerate() {
        if !EXPIRY_CUES.contains(&token.to_ascii_lowercase().as_str()) {
            continue;
        }
        let mut after = &tokens[at + 1..];
        if after.first().is_some_and(|w| w.eq_ignore_ascii_case("on")) {
            after = &after[1..];
        }
        match date_at(after) {
            Some(day) => {
                dated.insert(day);
            }
            None => undated += 1,
        }
    }
    if undated > 0 || dated.len() > 1 {
        return None;
    }
    if let Some(day) = dated.into_iter().next() {
        return Some(day);
    }
    let bare: Vec<(usize, Day)> = tokens.iter().enumerate().filter_map(|(at, t)| Some((at, iso(t)?))).collect();
    let distinct: BTreeSet<Day> = bare.iter().map(|(_, day)| *day).collect();
    if distinct.len() != 1 {
        return None;
    }
    let beside = |at: usize| {
        let (from, to) = (at.saturating_sub(3), (at + 3).min(tokens.len()));
        tokens[from..to]
            .iter()
            .enumerate()
            .any(|(offset, w)| from + offset != at && GRANT_WORDS.contains(&w.to_ascii_lowercase().as_str()))
    };
    bare.iter().all(|(at, _)| !beside(*at)).then(|| bare[0].1)
}

fn identifier(token: &str) -> bool {
    let Some((prefix, rest)) = token.split_once('-') else {
        return false;
    };
    (1..=6).contains(&prefix.len())
        && prefix.bytes().all(|b| b.is_ascii_uppercase())
        && !NOT_IDENTIFIERS.contains(&prefix)
        && !rest.is_empty()
        && rest.len() <= 24
        && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && rest.bytes().last().is_some_and(|b| b.is_ascii_alphanumeric())
        && (prefix == "REQ" || rest.bytes().any(|b| b.is_ascii_digit()))
}

fn identifiers(line: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in words(line) {
        if identifier(word) && !found.iter().any(|known| known == word) {
            found.push(word.to_owned());
        }
    }
    found
}

/// The text of `line` outside inline code and double quotes; an unclosed span runs to the end.
fn operative(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let (mut code, mut quoted) = (false, false);
    for c in line.chars() {
        match c {
            '`' if !quoted => code = !code,
            '"' | '\u{201c}' | '\u{201d}' if !code => quoted = !quoted,
            _ if code || quoted => {}
            _ => out.push(c),
        }
    }
    out
}

fn obligation(operative: &str) -> bool {
    let lower = operative.to_ascii_lowercase();
    if lower.contains("rfc 2119") || lower.contains("rfc2119") || lower.contains("rfc 8174") || lower.contains("bcp 14") {
        return false;
    }
    operative
        .split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| KEYWORDS.contains(&word))
}

/// An exception cue that no negation or "none" disowns.
fn exception(operative: &str) -> bool {
    let tokens: Vec<String> = operative
        .split(|c: char| !(c.is_ascii_alphabetic() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    tokens.iter().enumerate().any(|(at, word)| {
        if !EXCEPTION_CUES.contains(&word.as_str()) {
            return false;
        }
        let negated = (at.saturating_sub(4)..at).any(|index| {
            let token = tokens[index].as_str();
            (NEGATIONS.contains(&token) && !(index > 0 && matches!(tokens[index - 1].as_str(), "must" | "shall")))
                || token.ends_with("n't")
        });
        let none = tokens.get(at + 1).is_some_and(|next| matches!(next.as_str(), "none" | "nil" | "na"));
        !negated && !none
    })
}

/// A fence marker of at least three backticks or tildes: its character and length.
fn opens(line: &str) -> Option<(char, usize)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|c| *c == mark).count();
    (length >= 3).then_some((mark, length))
}

fn closes(line: &str, mark: char, length: usize) -> bool {
    line.chars().all(|c| c == mark || c == ' ') && line.chars().take_while(|c| *c == mark).count() >= length
}

fn bullet(line: &str) -> bool {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let marked = line.starts_with(['-', '*', '+']) && (line.len() == 1 || line[1..].starts_with(' '));
    marked || line.starts_with('|') || (rest.len() < line.len() && (rest.starts_with(". ") || rest.starts_with(") ")))
}

/// A relative path as written, normalized below `dir`; `None` when it leaves the working folder.
fn join(dir: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = if target.starts_with('/') || dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    let path = parts.join("/");
    safe_path(&path).then_some(path)
}

fn link_target(raw: &str) -> Option<&str> {
    let raw = raw.trim().trim_start_matches('<');
    let end = raw.find(['>', ')', ' ', '"', '\'']).unwrap_or(raw.len());
    let target = raw[..end].split(['#', '?']).next().unwrap_or("");
    (!target.is_empty() && !target.contains("://") && !target.starts_with("mailto:")).then_some(target)
}

/// A backticked token shaped like a file path: a slash, or a name with a lettered extension.
fn path_like(token: &str) -> Option<&str> {
    let path = match token.rsplit_once(':') {
        Some((path, line)) if line.split('-').all(|n| number(n, 1..=7).is_some()) => path,
        _ => token,
    };
    let name = path.rsplit('/').next().unwrap_or("");
    let lettered = name.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && ext.len() <= 8
            && ext.bytes().any(|b| b.is_ascii_alphabetic())
            && ext.bytes().all(|b| b.is_ascii_alphanumeric())
    });
    ((path.contains('/') || lettered) && !path.contains("://") && !path.contains(' ')).then_some(path)
}

/// The forms of one evidence reference to open: a link resolves from the document's folder only;
/// a backticked path is tried from the folder root and from the document's folder.
fn candidates(line: &str, dir: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        let tail = &rest[at + 2..];
        if let Some(path) = link_target(tail).and_then(|target| join(dir, target)) {
            found.push(vec![path]);
        }
        rest = tail;
    }
    for (index, span) in line.split('`').enumerate() {
        if index % 2 == 0 {
            continue;
        }
        let Some(path) = path_like(span.trim()) else {
            continue;
        };
        let mut tries: Vec<String> = Vec::new();
        for form in [join("", path), join(dir, path)].into_iter().flatten() {
            if !tries.contains(&form) {
                tries.push(form);
            }
        }
        if !tries.is_empty() {
            found.push(tries);
        }
    }
    found
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    Present,
    Missing,
    Unread,
}

struct Observed {
    path: String,
    presence: Presence,
}

struct Excepted {
    line: u32,
    expiry: Option<Day>,
}

struct Obligation {
    line: u32,
    id: Option<String>,
    section: usize,
    block: usize,
    exceptions: Vec<Excepted>,
    evidence: Vec<Observed>,
}

struct Pending {
    line: u32,
    section: usize,
    block: usize,
    named: Vec<String>,
    expiry: Option<Day>,
}

struct Meta {
    usable: bool,
    section: usize,
    block: usize,
}

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

/// Open one evidence path through the rooted reader. Only a stopped or exhausted read ends the audit.
fn probe(
    reader: &mut Evidence<'_>,
    seen: &mut BTreeMap<String, Presence>,
    path: &str,
) -> Option<Presence> {
    if let Some(known) = seen.get(path) {
        return Some(*known);
    }
    let presence = match reader.load(path) {
        Ok(Some(_)) => Presence::Present,
        Ok(None) => Presence::Missing,
        Err(ReadFailure::Unusable | ReadFailure::PerFile) => Presence::Unread,
        Err(ReadFailure::Stopped | ReadFailure::Limit) => return None,
    };
    seen.insert(path.to_owned(), presence);
    Some(presence)
}

fn prepare_bounded(
    root: &Path,
    style: Style,
    today: Day,
    returned: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<super::render::VerifiedFact> {
    let mut reader = Evidence::open(root, budget.token(), READS).ok()?;
    let doc = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc).cloned().collect();
    let text = reader.load(&doc).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let span = generated::observed_lines(&text, &observed)?;
    let dir = doc.rsplit_once('/').map_or("", |(dir, _)| dir);
    let (markers, open): (Markers, Vec<(u32, u32)>) = statuses(&text);
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > MAX_LINES {
        return None;
    }

    let mut meta: Vec<Meta> = Vec::with_capacity(lines.len());
    let (mut section, mut block) = (0usize, 0usize);
    let mut headings: Vec<Option<String>> = vec![None];
    let (mut fenced, mut comment): (Option<(char, usize)>, bool) = (None, false);
    for each in budget.iter(lines.iter()) {
        let line = each.ok()?.trim();
        let mut usable = false;
        if let Some((mark, length)) = fenced {
            if closes(line, mark, length) {
                fenced = None;
            }
        } else if comment {
            comment = !line.contains("-->");
        } else if let Some(fence) = opens(line) {
            fenced = Some(fence);
            block += 1;
        } else if line.starts_with("<!--") {
            comment = !line.contains("-->");
        } else if line.starts_with('>') || line.contains("{{") || line.contains("{%") || line.contains("<%") {
        } else if let Some((_, title)) = heading(line) {
            section += 1;
            block += 1;
            headings.push(identifiers(title).into_iter().next());
        } else if line.is_empty() {
            block += 1;
        } else {
            if bullet(line) {
                block += 1;
            }
            usable = true;
        }
        meta.push(Meta { usable, section, block });
    }

    let mut found: Vec<Obligation> = Vec::new();
    let mut pending: Vec<Pending> = Vec::new();
    for each in budget.iter(span.iter()) {
        let number = *each.ok()?;
        let Some(at) = (number as usize).checked_sub(1).filter(|at| *at < lines.len()) else {
            continue;
        };
        if !meta[at].usable {
            continue;
        }
        let (line, sight) = (lines[at], operative(lines[at]));
        let (section, block) = (meta[at].section, meta[at].block);
        if obligation(&sight) {
            if found.len() >= MAX_OBLIGATIONS {
                return None;
            }
            let id = identifiers(line).into_iter().next().or_else(|| headings[section].clone());
            found.push(Obligation { line: number, id, section, block, exceptions: Vec::new(), evidence: Vec::new() });
            if exception(&sight) {
                let at = found.len() - 1;
                found[at].exceptions.push(Excepted { line: number, expiry: expiry(line) });
            }
        } else if exception(&sight) {
            if pending.len() > MAX_OBLIGATIONS * MAX_EXCEPTIONS {
                return None;
            }
            pending.push(Pending { line: number, section, block, named: identifiers(line), expiry: expiry(line) });
        }
    }
    if found.is_empty() {
        return None;
    }
    for each in budget.iter(pending.iter()) {
        let note = each.ok()?;
        let owners: Vec<usize> = if note.named.is_empty() {
            let same = |select: &dyn Fn(&Obligation) -> bool| -> Vec<usize> {
                (0..found.len()).filter(|at| select(&found[*at])).collect()
            };
            let paragraph = same(&|o| o.block == note.block);
            if paragraph.is_empty() { same(&|o| o.section == note.section) } else { paragraph }
        } else {
            (0..found.len()).filter(|at| found[*at].id.as_ref().is_some_and(|id| note.named.contains(id))).collect()
        };
        // An exception that could belong to several obligations binds to none.
        if owners.len() > 1 && note.named.is_empty() {
            return None;
        }
        for at in owners {
            if found[at].exceptions.len() >= MAX_EXCEPTIONS {
                return None;
            }
            found[at].exceptions.push(Excepted { line: note.line, expiry: note.expiry });
        }
    }
    for item in found.iter_mut() {
        item.exceptions.sort_by_key(|entry| entry.line);
    }

    let own: BTreeSet<u32> = found.iter().map(|item| item.line).collect();
    let mut seen: BTreeMap<String, Presence> = BTreeMap::new();
    for item in found.iter_mut() {
        let mut shown: BTreeSet<String> = BTreeSet::new();
        for number in [item.line, item.line + 1] {
            let Some(at) = (number as usize).checked_sub(1).filter(|at| *at < lines.len()) else {
                continue;
            };
            // The next line is evidence only inside the span, in the same paragraph, and no obligation.
            let next = number != item.line;
            if !span.contains(&number) || !meta[at].usable || next && (own.contains(&number) || meta[at].block != item.block) {
                continue;
            }
            for tries in candidates(lines[at], dir) {
                budget.charge_matches(1).ok()?;
                let mut hits: Vec<(&String, Presence)> = Vec::new();
                for path in &tries {
                    hits.push((path, probe(&mut reader, &mut seen, path)?));
                }
                let present: Vec<&(&String, Presence)> = hits.iter().filter(|(_, p)| *p == Presence::Present).collect();
                let (path, presence) = match present.len() {
                    0 => hits.iter().find(|(_, p)| *p == Presence::Unread).unwrap_or(&hits[0]).to_owned(),
                    1 => *present[0],
                    _ => return None,
                };
                if !shown.insert(path.clone()) {
                    continue;
                }
                if item.evidence.len() >= MAX_EVIDENCE {
                    return None;
                }
                item.evidence.push(Observed { path: path.clone(), presence });
            }
        }
    }

    let cite_style = if style.wiki { CitationStyle::Wiki } else { CitationStyle::Code };
    let cite = |line: u32| {
        render_citation(&doc, Some(LineAnchor { first: u64::from(line), through: None, outside: false }), cite_style)
    };
    let mut out = FactText::new(style.max_bytes);
    out.literal("Requirement audit of ")?;
    out.push(&render_citation(&doc, None, CitationStyle::Code)?)?;
    if style.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal(", as of ")?;
    out.push(&render_token(TokenKind::Value, &show(today))?)?;
    out.literal("; obligations: ")?;
    out.push(&render_token(TokenKind::Value, &found.len().to_string())?)?;
    out.literal(".")?;
    for item in &found {
        budget.token().checkpoint().ok()?;
        out.literal("\n- ")?;
        match &item.id {
            Some(id) => out.push(&render_token(TokenKind::Value, id)?)?,
            None => out.literal("obligation")?,
        }
        out.literal(" ")?;
        out.push(&cite(item.line)?)?;
        if let Some((at, status)) = nearest(&markers, item.line) {
            out.literal("; status ")?;
            out.literal(status.word())?;
            out.literal(" (marker ")?;
            out.push(&cite(at)?)?;
            out.literal(")")?;
        }
        if let Some((start, _)) = open.iter().find(|(s, e)| (*s..=*e).contains(&item.line)) {
            out.literal("; inside open questions (")?;
            out.push(&cite(*start)?)?;
            out.literal(")")?;
        }
        let mut cannot = false;
        for entry in &item.exceptions {
            out.literal("\n  exception ")?;
            out.push(&cite(entry.line)?)?;
            out.literal(": ")?;
            match entry.expiry {
                Some(day) if day < today => {
                    cannot = true;
                    out.literal("expired (")?;
                    out.push(&render_token(TokenKind::Value, &show(day))?)?;
                    out.literal(")")?;
                }
                Some(day) => {
                    out.literal("in force until ")?;
                    out.push(&render_token(TokenKind::Value, &show(day))?)?;
                }
                None => out.literal("no expiry stated")?,
            }
        }
        if item.evidence.is_empty() {
            out.literal("\n  no evidence path stated")?;
        } else {
            out.literal("\n  evidence: ")?;
            for (index, observed) in item.evidence.iter().enumerate() {
                if index > 0 {
                    out.literal("; ")?;
                }
                match observed.presence {
                    Presence::Present => {
                        out.push(&render_citation(&observed.path, None, CitationStyle::Code)?)?;
                        out.literal(" present")?;
                    }
                    Presence::Missing | Presence::Unread => {
                        cannot = true;
                        out.literal("`")?;
                        out.push(&render_token(TokenKind::Value, &observed.path)?)?;
                        out.literal(if observed.presence == Presence::Missing { "` missing" } else { "` unreadable" })?;
                    }
                }
            }
        }
        if cannot {
            out.literal("\n  An expired exception or missing evidence cannot close this obligation.")?;
        }
    }
    out.finish(reader.verify_cited(root)?)
}

#[cfg(test)]
fn prepare(
    root: &Path,
    style: Style,
    today: Day,
    returned: &[Observation],
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<super::render::VerifiedFact> {
    let budget = ScanBudget::new(super::budget::StopToken::new(cancel, None), SCAN);
    prepare_bounded(root, style, today, returned, &budget)
}

/// Whether this event may start an audit: the switch and a prose read.
fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_requirement_obligations
        && returned.iter().any(|o| is_prose(&o.path) && safe_path(&o.path))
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
        hooks.sessions.task_slot(cx.key, TaskKind::RequirementAudit, root).filter(|slot| *slot.payload == TaskPayload::RequirementAudit)?.id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, Duration::from_millis(100)) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let returned = returned.to_vec();
    let style = Style { wiki: cx.wording.wiki, prefix: cx.wording.prefix, max_bytes: cx.wording.max_bytes };
    let today = day_of(cx.now);
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |budget| prepare_bounded(&root_path, style, today, &returned, budget))
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"requirement-obligations/2",
        &[index.as_bytes(), fact.root().as_os_str().as_encoded_bytes(), fact.text().as_bytes()],
    );
    let id = format!("obligations:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::RequirementAudit, root)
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

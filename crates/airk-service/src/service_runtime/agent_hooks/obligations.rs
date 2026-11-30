// SPDX-License-Identifier: Apache-2.0
//! N34, decision A33: bind each obligation of a policy or inventory to its exceptions and evidence.
//!
//! After an explicit `audit_requirement` request and a completed read of a Markdown document, the
//! lines of the returned span are scanned mechanically for:
//!
//! - obligations: a line with `MUST`, `SHALL` or `REQUIRED` in capitals (so also `MUST NOT`), with
//!   any requirement identifier token (`R-12`, `SEC-3`, `REQ-AUTH`) on the line or in the nearest
//!   heading of its section;
//! - exceptions: a line with an exception cue (except, exception, waiver, exempt) and a date,
//!   either ISO `YYYY-MM-DD` or the date after an expiry cue (`until`, `expires`, `expiry`,
//!   `through`) in ISO, `20 Nov 2026` or `Nov 20, 2026` form. A line that names requirement
//!   identifiers applies to those obligations; any other applies to every obligation of its
//!   section, and one on an obligation's own line applies to that obligation;
//! - evidence: relative links, or backticked paths, on the obligation line or the line after it,
//!   each checked for existence in the working folder through the rooted `Tree`.
//!
//! Today's date comes from the service clock, which the caller supplies. An exception dated before
//! today is "expired"; a later or equal date is "in force until <date>"; no date, or several
//! undistinguished dates, is "no expiry stated". The nearest N19 status marker and "Open
//! questions" label of the obligation are reported with it.
//!
//! Output holds identifiers, paths, lines, dates and closed words, never obligation prose. It says
//! that an expired exception or missing evidence cannot close the obligation. A document with no
//! obligation, an unreadable or stale file, a credential-like token or any bound exceeded delivers
//! nothing. Whether a control actually observes an obligation stays with a person.

use super::claims::{MAX_DOC_BYTES, Tree, head_commit, is_prose, safe_path};
use super::definitions::{Markers, heading, nearest, statuses};
use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings};
use airk_core::identity::framed_digest;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tokio::time::Instant;

const MAX_OBLIGATIONS: usize = 8;
const MAX_EXCEPTIONS: usize = 3;
const MAX_EVIDENCE: usize = 6;
const KEYWORDS: [&str; 3] = ["MUST", "SHALL", "REQUIRED"];
const EXCEPTION_CUES: [&str; 9] = [
    "except", "exception", "exceptions", "exempt", "exempted", "exemption", "exemptions",
    "waiver", "waivers",
];
const EXPIRY_CUES: [&str; 6] = ["until", "till", "through", "expires", "expiry", "expiration"];
const NOT_IDENTIFIERS: [&str; 10] = ["SHA", "UTF", "ISO", "MD", "RFC", "CVE", "TLS", "AES", "RSA", "USB"];
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const SECRET_MARKERS: [&str; 10] = [
    "secret", "passw", "token", "credential", "apikey", "api_key", "private_key", "bearer", "sk-", "akia",
];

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

/// The expiry of one exception line: the date after an expiry cue, else a single ISO date.
fn expiry(line: &str) -> Option<Day> {
    let tokens = words(line);
    for (at, token) in tokens.iter().enumerate() {
        if !EXPIRY_CUES.contains(&token.to_ascii_lowercase().as_str()) {
            continue;
        }
        let mut after = &tokens[at + 1..];
        if after.first().is_some_and(|w| w.eq_ignore_ascii_case("on")) {
            after = &after[1..];
        }
        if let Some(day) = date_at(after) {
            return Some(day);
        }
    }
    let dates: BTreeSet<Day> = tokens.iter().filter_map(|token| iso(token)).collect();
    (dates.len() == 1).then(|| dates.into_iter().next()).flatten()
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

fn obligation(line: &str) -> bool {
    line.split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| KEYWORDS.contains(&word))
}

fn exception(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    // A statement that none exist records no exception.
    if ["no exception", "no waiver", "no exemption", "without exception", "without waiver"]
        .iter()
        .any(|negation| lower.contains(negation))
    {
        return false;
    }
    lower
        .split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| EXCEPTION_CUES.contains(&word))
}

fn fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("```") || line.starts_with("~~~")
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

/// One candidate evidence path of a line: the form to display and the forms to try.
struct Candidate {
    shown: String,
    tries: Vec<String>,
}

fn candidates(line: &str, dir: &str) -> Vec<Candidate> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        let tail = &rest[at + 2..];
        if let Some(path) = link_target(tail).and_then(|target| join(dir, target)) {
            found.push(Candidate { shown: path.clone(), tries: vec![path] });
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
        let (rooted, relative) = (join("", path), join(dir, path));
        let tries: Vec<String> = [rooted.clone(), relative].into_iter().flatten().collect();
        if let Some(shown) = rooted.or_else(|| tries.first().cloned()) {
            found.push(Candidate { shown, tries });
        }
    }
    found
}

struct Exception {
    line: u32,
    expiry: Option<Day>,
}

struct Evidence {
    path: String,
    present: bool,
}

struct Obligation {
    line: u32,
    id: Option<String>,
    exceptions: Vec<Exception>,
    evidence: Vec<Evidence>,
}

struct Prepared {
    worktree: PathBuf,
    text: String,
}

fn secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    SECRET_MARKERS.iter().any(|marker| lower.contains(marker))
}

fn prepare(
    root: &Path,
    wiki: bool,
    prefix: bool,
    today: Day,
    returned: &[Observation],
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let mut tree = Tree::new(root, cancel)?;
    let doc = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc).cloned().collect();
    let text = tree.read(&doc, MAX_DOC_BYTES)?;
    let span = generated::observed_lines(&text, &observed)?;
    let dir = doc.rsplit_once('/').map_or("", |(dir, _)| dir);
    let (markers, open): (Markers, Vec<(u32, u32)>) = statuses(&text);

    // Section index and heading identifier of every line, outside code fences.
    let lines: Vec<&str> = text.lines().collect();
    let (mut section, mut inside) = (0usize, false);
    let mut headings: Vec<Option<String>> = vec![None];
    let mut sections = vec![0usize; lines.len()];
    let mut skipped = vec![false; lines.len()];
    for (index, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if fence(line) {
            inside = !inside;
            skipped[index] = true;
        } else if inside {
            skipped[index] = true;
        } else if let Some((_, title)) = heading(line) {
            section += 1;
            headings.push(identifiers(title).into_iter().next());
            skipped[index] = true;
        }
        sections[index] = section;
    }
    let usable = |number: u32| {
        span.contains(&number)
            && number as usize <= lines.len()
            && !skipped[number as usize - 1]
    };

    let mut found: Vec<Obligation> = Vec::new();
    for &number in &span {
        if !usable(number) || !obligation(lines[number as usize - 1]) {
            continue;
        }
        let line = lines[number as usize - 1];
        let id = identifiers(line).into_iter().next().or_else(|| headings[sections[number as usize - 1]].clone());
        found.push(Obligation { line: number, id, exceptions: Vec::new(), evidence: Vec::new() });
    }
    if found.is_empty() || found.len() > MAX_OBLIGATIONS {
        return None;
    }
    let own: BTreeSet<u32> = found.iter().map(|item| item.line).collect();

    for &number in &span {
        if !usable(number) || !exception(lines[number as usize - 1]) {
            continue;
        }
        let line = lines[number as usize - 1];
        let named = identifiers(line);
        let expires = expiry(line);
        for item in found.iter_mut() {
            let applies = item.line == number
                || if named.is_empty() {
                    sections[item.line as usize - 1] == sections[number as usize - 1]
                } else {
                    item.id.as_ref().is_some_and(|id| named.contains(id))
                };
            if applies {
                if item.exceptions.len() >= MAX_EXCEPTIONS {
                    return None;
                }
                item.exceptions.push(Exception { line: number, expiry: expires });
            }
        }
    }

    let mut checked = 0usize;
    for item in found.iter_mut() {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for number in [item.line, item.line + 1] {
            // The next line is evidence only when it is part of the span and no obligation of its own.
            if !usable(number) || (number != item.line && own.contains(&number)) {
                continue;
            }
            for candidate in candidates(lines[number as usize - 1], dir) {
                if !seen.insert(candidate.shown.clone()) {
                    continue;
                }
                if item.evidence.len() >= MAX_EVIDENCE {
                    return None;
                }
                checked += 1;
                let mut present = false;
                for path in &candidate.tries {
                    if tree.exists(path)? {
                        present = true;
                        break;
                    }
                }
                item.evidence.push(Evidence { path: candidate.shown, present });
            }
        }
    }
    if checked > MAX_OBLIGATIONS * MAX_EVIDENCE || tree.over || !tree.current(&[doc.as_str()]) {
        return None;
    }
    let tokens = found
        .iter()
        .filter_map(|item| item.id.as_deref())
        .chain(found.iter().flat_map(|item| item.evidence.iter().map(|e| e.path.as_str())));
    if tokens.into_iter().any(secret) {
        return None;
    }

    let worktree = std::fs::canonicalize(root).ok()?;
    let p = |path: &str, line: u32| {
        if wiki { format!("[[{path}]]:{line}") } else { format!("`{path}:{line}`") }
    };
    let label = match (prefix, head_commit(&worktree)) {
        (true, Some(commit)) => format!(" (AIRK, working copy at commit {commit})"),
        (true, None) => " (AIRK, read from the working folder)".to_owned(),
        (false, Some(commit)) => format!(" (commit {commit})"),
        (false, None) => String::new(),
    };
    let mut out = format!("Requirement audit of `{doc}`{label}, as of {}; obligations: {}.", show(today), found.len());
    for item in &found {
        let name = item.id.as_deref().unwrap_or("obligation");
        out.push_str(&format!("\n- {name} {}", p(&doc, item.line)));
        if let Some((at, status)) = nearest(&markers, item.line) {
            out.push_str(&format!("; status {} (marker {})", status.word(), p(&doc, at)));
        }
        if let Some((start, _)) = open.iter().find(|(s, e)| (*s..=*e).contains(&item.line)) {
            out.push_str(&format!("; inside open questions ({})", p(&doc, *start)));
        }
        let mut cannot = false;
        for entry in &item.exceptions {
            let state = match entry.expiry {
                Some(day) if day < today => {
                    cannot = true;
                    format!("expired ({})", show(day))
                }
                Some(day) => format!("in force until {}", show(day)),
                None => "no expiry stated".to_owned(),
            };
            out.push_str(&format!("\n  exception {}: {state}", p(&doc, entry.line)));
        }
        if item.evidence.is_empty() {
            out.push_str("\n  no evidence path stated");
        } else {
            let each: Vec<String> = item
                .evidence
                .iter()
                .map(|e| format!("`{}` {}", e.path, if e.present { "present" } else { "missing" }))
                .collect();
            out.push_str(&format!("\n  evidence: {}", each.join("; ")));
            cannot |= item.evidence.iter().any(|e| !e.present);
        }
        if cannot {
            out.push_str("\n  An expired exception or missing evidence cannot close this obligation.");
        }
    }
    Some(Prepared { worktree, text: out })
}

/// Whether this event may start an audit: the switch, an open request and a prose read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_requirement_obligations
        && requested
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
    {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, hooks.sessions.requirement_audit(cx.key, root), returned)
        {
            return None;
        }
    }
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let (root_path, returned, wording) = (Path::new(root).to_owned(), returned.to_vec(), (cx.wording.wiki, cx.wording.prefix));
    let today = day_of(cx.now);
    let prepared = match generated::run(&gate, format!("{:?}", cx.key), deadline, move |cancel| {
        prepare(&root_path, wording.0, wording.1, today, &returned, cancel)
    })
    .await
    {
        generated::Run::Done(Some(prepared)) => prepared,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let digest = framed_digest(
        b"requirement-obligations/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    let fact = format!("obligations:{digest}");
    Some(Ok(admit_legacy_after_read(cx, &fact, prepared.text, deadline, |sessions| {
        sessions.requirement_audit(cx.key, root)
    })))
}

#[cfg(test)]
mod tests;

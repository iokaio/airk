// SPDX-License-Identifier: Apache-2.0
//! Bearing N24 (decision A58). After an explicit request to reconstruct an incident timeline, use
//! only files returned in that request's turn. Timestamped log lines from two to four single-host
//! sources are events; each needs a fully valid leading timestamp. The hook groups events that share
//! an ID field value across sources (the value itself is never shown), reports zones and the clock
//! offsets stated for named sources, and gives an order only within one source, by a counter whose
//! increment site (directly or through a read alias line) is bound to the same ID field, or across
//! sources whose printed times differ by more than the stated offsets. Anything ambiguous delivers
//! nothing, and no cause is attributed. Output is built only from guarded tokens and verified
//! citations.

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
    hook::{Observation, line_sha256},
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tokio::time::Instant;

/// Files whose returned lines are considered, sources and evidence together.
const MAX_FILES: usize = 8;
/// Timestamped sources; more is over the bound.
const MAX_SOURCES: usize = 4;
/// Returned lines considered in one file.
const MAX_LINES: usize = 4_000;
/// Events in one source; more is over the bound.
const MAX_EVENTS: usize = 200;
/// A longer returned line is over the bound.
const MAX_LINE_BYTES: usize = 4_096;
const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024;
/// Lines, events and pairs charged to one resolution.
const MAX_WORK: usize = 400_000;
const MAX_GROUPS: usize = 4;
const MAX_GROUP_LINES: usize = 6;
const MAX_SOURCE_ORDER: usize = 8;
const MAX_CROSS_PAIRS: usize = 3;
/// Lines around an increment that must name the grouped ID field.
const BINDING_WINDOW: u32 = 10;
const COUNTERS: [&str; 5] = ["attempts", "attempt", "generation", "seq", "sequence"];

fn safe_path(path: &str) -> bool {
    path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !secret_marker(path)
}

fn code_path(path: &str) -> bool {
    path.ends_with(".rs") || path.ends_with(".sql")
}

fn eligible(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_incident_timeline && returned.iter().any(|item| safe_path(&item.path))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[derive(Debug, PartialEq, Eq)]
enum Stamp {
    /// Not a timestamped line.
    None,
    /// Starts like a timestamp but is not a valid one.
    Malformed,
    /// Microseconds on the printed clock and the zone offset in seconds (`None`: no zone).
    Valid(i64, Option<i64>),
}

/// A complete leading timestamp followed by whitespace.
fn timestamp(line: &str) -> Stamp {
    let b = line.as_bytes();
    let starts = b.len() >= 4 && b[..4].iter().all(u8::is_ascii_digit) && b.get(4) == Some(&b'-');
    if !starts {
        return Stamp::None;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = line.get(range)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let parse = || -> Option<(i64, Option<i64>)> {
        if b.len() < 19
            || b[7] != b'-'
            || !matches!(b[10], b'T' | b' ')
            || b[13] != b':'
            || b[16] != b':'
        {
            return None;
        }
        let (year, month, day) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
        let (hour, minute, second) = (digits(11..13)?, digits(14..16)?, digits(17..19)?);
        if !(1..=12).contains(&month)
            || !(1..=days_in_month(year, month)).contains(&day)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return None;
        }
        let mut at = 19;
        let mut micros = 0;
        if b.get(at) == Some(&b'.') {
            let start = at + 1;
            let end = start + b[start..].iter().take_while(|c| c.is_ascii_digit()).count();
            if end == start || end - start > 9 {
                return None;
            }
            micros = format!("{:0<6}", &line[start..end])[..6].parse().ok()?;
            at = end;
        }
        let zone = match b.get(at) {
            Some(b'Z') => {
                at += 1;
                Some(0)
            }
            Some(sign @ (b'+' | b'-')) => {
                if b.get(at + 3) != Some(&b':') {
                    return None;
                }
                let (h, m) = (digits(at + 1..at + 3)?, digits(at + 4..at + 6)?);
                if h > 23 || m > 59 {
                    return None;
                }
                let offset = h * 3600 + m * 60;
                at += 6;
                Some(if *sign == b'-' { -offset } else { offset })
            }
            _ => None,
        };
        if b.get(at).is_some_and(|c| !c.is_ascii_whitespace()) {
            return None;
        }
        let seconds = days(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
        Some((seconds * 1_000_000 + micros, zone))
    };
    match parse() {
        Some((micros, zone)) => Stamp::Valid(micros, zone),
        None => Stamp::Malformed,
    }
}

/// The line without double-quoted spans, so quoted message text cannot supply fields.
fn unquoted(line: &str) -> Option<String> {
    let mut out = String::with_capacity(line.len());
    let mut quoted = false;
    let mut escaped = false;
    for ch in line.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quoted = false;
                out.push(' ');
            }
            continue;
        }
        if ch == '"' {
            quoted = true;
        } else {
            out.push(ch);
        }
    }
    (!quoted).then_some(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Event {
    line: u32,
    micros: i64,
    zone: Option<i64>,
    host: Option<String>,
    /// ID field name and value; a field given two different values is dropped.
    ids: BTreeMap<String, String>,
    counters: BTreeMap<&'static str, u64>,
}

fn event(line: u32, text: &str, micros: i64, zone: Option<i64>) -> Option<Event> {
    let fields = unquoted(text)?;
    let mut host = None;
    let mut ids: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut counters = BTreeMap::new();
    for word in fields.split_whitespace() {
        let Some((key, value)) = word.split_once('=') else {
            continue;
        };
        let value = value.trim_end_matches([',', ';']);
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || value.is_empty()
        {
            continue;
        }
        if key == "host" {
            if host.as_deref().is_some_and(|old: &str| old != value) {
                return None;
            }
            host = Some(value.to_owned());
        } else if key == "id" || key.ends_with("_id") {
            let entry = ids
                .entry(key.to_owned())
                .or_insert_with(|| Some(value.to_owned()));
            if entry.as_deref() != Some(value) {
                *entry = None;
            }
        } else if let Some(counter) = COUNTERS.iter().find(|c| **c == key)
            && let Ok(count) = value.parse::<u64>()
        {
            counters.insert(*counter, count);
        }
    }
    Some(Event {
        line,
        micros,
        zone,
        host,
        ids: ids
            .into_iter()
            .filter_map(|(key, value)| Some((key, value?)))
            .collect(),
        counters,
    })
}

struct Source {
    path: String,
    /// The single host value of the stream, else the file stem.
    label: String,
    events: Vec<Event>,
}

impl Source {
    fn zone(&self) -> Option<i64> {
        let zones: BTreeSet<Option<i64>> = self.events.iter().map(|e| e.zone).collect();
        match zones.into_iter().collect::<Vec<_>>().as_slice() {
            [Some(zone)] => Some(*zone),
            _ => None,
        }
    }
}

/// A returned line of any considered file.
struct Line {
    path: String,
    number: u32,
    text: String,
}

#[derive(Default)]
struct Evidence24 {
    sources: Vec<Source>,
    lines: Vec<Line>,
}

/// Verified returned lines, by file.
type Observed = BTreeMap<String, BTreeMap<u32, String>>;

fn stem(path: &str) -> &str {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    leaf.split('.').next().unwrap_or(leaf)
}

fn gather(
    evidence: &mut Evidence<'_>,
    observed: &Observed,
    budget: &ScanBudget<'_>,
) -> Option<Evidence24> {
    if observed.len() > MAX_FILES {
        return None;
    }
    let mut out = Evidence24::default();
    for entry in budget.iter(observed) {
        let (path, lines) = entry.ok()?;
        if !safe_path(path) || lines.len() > MAX_LINES {
            return None;
        }
        let text = evidence.load(path).ok()??;
        budget.charge_bytes(text.len()).ok()?;
        let all: Vec<&str> = text.split('\n').collect();
        let mut events = Vec::new();
        for item in budget.iter(lines) {
            let (&number, digest) = item.ok()?;
            let line = *all.get((number as usize).checked_sub(1)?)?;
            if line_sha256(line) != *digest || line.len() > MAX_LINE_BYTES {
                return None;
            }
            match timestamp(line) {
                Stamp::Malformed => return None,
                Stamp::Valid(micros, zone) if !code_path(path) => {
                    events.push(event(number, line, micros, zone)?);
                    if events.len() > MAX_EVENTS {
                        return None;
                    }
                }
                _ => (),
            }
            out.lines.push(Line {
                path: path.clone(),
                number,
                text: line.to_owned(),
            });
        }
        if !events.is_empty() {
            let hosts: BTreeSet<&str> = events.iter().filter_map(|e| e.host.as_deref()).collect();
            let label = match hosts.into_iter().collect::<Vec<_>>().as_slice() {
                [] => stem(path).to_owned(),
                [host] if events.iter().all(|e| e.host.is_some()) => (*host).to_owned(),
                // Two hosts in one file, or some lines without the host: not one clock.
                _ => return None,
            };
            out.sources.push(Source {
                path: path.clone(),
                label,
                events,
            });
        }
    }
    (2..=MAX_SOURCES)
        .contains(&out.sources.len())
        .then_some(out)
}

fn word_at(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        before.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            && after.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
    })
}

/// The signed seconds of the one `±N s` offset stated on a clock line for `label`.
fn stated_offset(text: &str, label: &str) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    if !word_at(text, label)
        || !word_at(&lower, "clock")
        || !(word_at(&lower, "offset") || word_at(&lower, "skew"))
    {
        return None;
    }
    let words: Vec<&str> = lower.split_whitespace().collect();
    let mut found = None;
    for (i, word) in words.iter().enumerate() {
        if !word.starts_with(['+', '-']) {
            continue;
        }
        let Ok(value) = word[1..].parse::<i64>() else {
            continue;
        };
        let unit = words.get(i + 1).copied().unwrap_or("");
        let scale = match unit.trim_end_matches(['.', ',', ';']) {
            "s" | "sec" | "secs" | "second" | "seconds" => 1,
            "min" | "mins" | "minute" | "minutes" => 60,
            _ => continue,
        };
        if found.is_some() {
            return None;
        }
        found = Some(if word.starts_with('-') { -value } else { value } * scale);
    }
    found
}

/// `name = name + 1` with word boundaries (not `+ 10`, not `retry_name`).
fn increments(text: &str, name: &str) -> bool {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let pattern = format!("{name} = {name} + 1");
    compact.match_indices(&pattern).any(|(at, _)| {
        let before = compact[..at].chars().next_back();
        let after = compact[at + pattern.len()..].chars().next();
        before.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
            && after.is_none_or(|c| !c.is_ascii_digit())
    })
}

fn comment(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed.starts_with("//") || trimmed.starts_with("--") || trimmed.starts_with('#')
}

/// Where a counter's order comes from: its alias line (if any) and its increment line.
struct Authority {
    alias: Option<(String, u32)>,
    increment: (String, u32),
}

/// An increment of `counter` in returned code whose nearby lines name the ID field `key`.
fn increment_site(lines: &[Line], counter: &str, key: &str) -> Option<(String, u32)> {
    let mut sites = lines
        .iter()
        .filter(|l| code_path(&l.path) && !comment(&l.text) && increments(&l.text, counter));
    let site = sites.next()?;
    if sites.next().is_some() {
        return None;
    }
    let bound = lines.iter().any(|l| {
        l.path == site.path
            && l.number.abs_diff(site.number) <= BINDING_WINDOW
            && !comment(&l.text)
            && word_at(&l.text, key)
    });
    bound.then(|| (site.path.clone(), site.number))
}

/// The authority for ordering a group's `counter` values bound to the ID field `key`: a direct
/// increment, or one returned `let counter = <value>.other;` line whose next lines log `counter`
/// with `key`, where `other` has a direct increment.
fn authority(lines: &[Line], counter: &str, key: &str) -> Option<Authority> {
    if let Some(increment) = increment_site(lines, counter, key) {
        return Some(Authority {
            alias: None,
            increment,
        });
    }
    let prefix = format!("let {counter} = ");
    let mut aliases = lines.iter().filter_map(|l| {
        if !code_path(&l.path) || comment(&l.text) {
            return None;
        }
        let rest = l.text.trim().strip_prefix(&prefix)?.strip_suffix(';')?;
        let (receiver, other) = rest.split_once('.')?;
        let plain =
            |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        (plain(receiver) && plain(other)).then_some((l, other))
    });
    let (line, other) = aliases.next()?;
    if aliases.next().is_some() || !COUNTERS.contains(&other) {
        return None;
    }
    let logged = lines.iter().any(|l| {
        l.path == line.path
            && (line.number + 1..=line.number + 3).contains(&l.number)
            && word_at(&l.text, counter)
            && word_at(&l.text, key)
    });
    let increment = increment_site(lines, other, key)?;
    logged.then(|| Authority {
        alias: Some((line.path.clone(), line.number)),
        increment,
    })
}

struct Writer {
    text: FactText,
    wiki: bool,
}

impl Writer {
    fn literal(&mut self, text: &'static str) -> Option<()> {
        self.text.literal(text)
    }

    fn value(&mut self, value: &str) -> Option<()> {
        self.text.push(&render_token(TokenKind::Value, value)?)
    }

    fn identifier(&mut self, value: &str) -> Option<()> {
        self.text.push(&render_token(TokenKind::Identifier, value)?)
    }

    fn cite(&mut self, path: &str, line: Option<u32>) -> Option<()> {
        let style = if self.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        };
        self.text.push(&render_citation(
            path,
            line.map(|first| LineAnchor {
                first: u64::from(first),
                through: None,
                outside: false,
            }),
            style,
        )?)
    }
}

fn counter_literal(counter: &str) -> &'static str {
    COUNTERS
        .iter()
        .find(|c| **c == counter)
        .copied()
        .unwrap_or("counter")
}

fn render(e: &Evidence24, budget: &ScanBudget<'_>, limit: usize, wiki: bool) -> Option<FactText> {
    let mut w = Writer {
        text: FactText::new(limit),
        wiki,
    };
    w.literal("Timeline facts (reads in this request's turn)\n")?;
    for source in &e.sources {
        w.literal("Source ")?;
        w.cite(&source.path, None)?;
        w.literal(": ")?;
        w.value(&source.events.len().to_string())?;
        w.literal(" event(s), ")?;
        match source.zone() {
            Some(0) => w.literal("zone Z.\n")?,
            Some(offset) => {
                w.literal("zone offset ")?;
                w.value(&format!("{offset:+}"))?;
                w.literal(" s.\n")?;
            }
            None => w.literal("no single zone.\n")?,
        }
    }
    // Zones: timestamps compare across sources only with one equal explicit zone each.
    let zoned = e.sources.iter().all(|s| s.zone().is_some())
        && e.sources
            .iter()
            .map(Source::zone)
            .collect::<BTreeSet<_>>()
            .len()
            == 1;
    if !zoned {
        w.literal("The sources use different or missing zones: compare them as windows.\n")?;
    }
    // Stated offsets bound to named sources.
    let mut offsets: BTreeMap<&str, (i64, &Line)> = BTreeMap::new();
    for source in &e.sources {
        let mut stated = e
            .lines
            .iter()
            .filter(|l| !e.sources.iter().any(|s| s.path == l.path))
            .filter_map(|l| stated_offset(&l.text, &source.label).map(|o| (o, l)));
        if let Some(first) = stated.next()
            && stated.next().is_none()
        {
            offsets.insert(source.path.as_str(), first);
        }
    }
    let bound = (offsets.len() == e.sources.len())
        .then(|| offsets.values().map(|(o, _)| o.unsigned_abs()).max())
        .flatten()
        .map(|largest| 2 * largest);
    match bound {
        Some(bound) => {
            w.literal("Stated clock offsets: ")?;
            for (index, source) in e.sources.iter().enumerate() {
                let (offset, line) = offsets.get(source.path.as_str())?;
                if index > 0 {
                    w.literal("; ")?;
                }
                w.cite(&source.path, None)?;
                w.literal(" ")?;
                w.value(&format!("{offset:+}"))?;
                w.literal(" s at ")?;
                w.cite(&line.path, Some(line.number))?;
            }
            w.literal(". Events closer than ")?;
            w.value(&bound.to_string())?;
            w.literal(" s across these sources cannot be ordered by timestamp.\n")?;
        }
        None => w.literal("No clock offset is stated for every source: across sources, compare events as windows.\n")?,
    }
    // Groups by an ID field value shared across sources; the value is not shown.
    let mut groups: BTreeMap<(&str, &str), Vec<(&Source, &Event)>> = BTreeMap::new();
    for source in &e.sources {
        for event in &source.events {
            budget.charge_matches(1).ok()?;
            for (key, value) in &event.ids {
                groups
                    .entry((key, value))
                    .or_default()
                    .push((source, event));
            }
        }
    }
    groups.retain(|_, members| {
        members
            .iter()
            .map(|(s, _)| s.path.as_str())
            .collect::<BTreeSet<_>>()
            .len()
            > 1
    });
    for ((key, _), members) in groups.iter().take(MAX_GROUPS) {
        w.literal("Events sharing one ")?;
        w.identifier(key)?;
        w.literal(" value (not shown): ")?;
        for (index, (source, event)) in members.iter().take(MAX_GROUP_LINES).enumerate() {
            if index > 0 {
                w.literal(", ")?;
            }
            w.cite(&source.path, Some(event.line))?;
        }
        w.literal(".\n")?;
        for counter in COUNTERS {
            let mut counted: Vec<(&Source, &Event, u64)> = members
                .iter()
                .filter_map(|(s, ev)| ev.counters.get(counter).map(|c| (*s, *ev, *c)))
                .collect();
            let values: BTreeSet<u64> = counted.iter().map(|(_, _, c)| *c).collect();
            if values.len() < 2 {
                continue;
            }
            counted.sort_by_key(|(s, ev, c)| (*c, s.path.clone(), ev.line));
            let Some(found) = authority(&e.lines, counter, key) else {
                w.literal("  ")?;
                w.literal(counter_literal(counter))?;
                w.literal(" values differ, but no increment bound to this ID field was read, so they are not used to order.\n")?;
                continue;
            };
            w.literal("  Ordered by ")?;
            w.literal(counter_literal(counter))?;
            w.literal(", not by timestamps: ")?;
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    w.literal(" before ")?;
                }
                w.literal(counter_literal(counter))?;
                w.literal("=")?;
                w.value(&value.to_string())?;
                w.literal(" at ")?;
                let sites: Vec<&(&Source, &Event, u64)> =
                    counted.iter().filter(|(_, _, c)| c == value).collect();
                for (i, (source, event, _)) in sites.iter().take(MAX_GROUP_LINES).enumerate() {
                    if i > 0 {
                        w.literal(" and ")?;
                    }
                    w.cite(&source.path, Some(event.line))?;
                }
            }
            w.literal(".")?;
            if let Some((path, line)) = &found.alias {
                w.literal(" Mapped at ")?;
                w.cite(path, Some(*line))?;
                w.literal(";")?;
            }
            w.literal(" increment at ")?;
            w.cite(&found.increment.0, Some(found.increment.1))?;
            w.literal(".\n")?;
            let reversed = counted.windows(2).any(|pair| {
                pair[0].2 < pair[1].2
                    && pair[0].0.path != pair[1].0.path
                    && pair[0].1.micros > pair[1].1.micros
            });
            if reversed {
                w.literal("  The printed timestamps run against this order.\n")?;
            }
        }
    }
    // Order within one source, by its own clock; equal times are not ordered.
    for source in &e.sources {
        if source.zone().is_none() && source.events.iter().any(|ev| ev.zone.is_some()) {
            continue;
        }
        let mut ordered: Vec<&Event> = source.events.iter().collect();
        ordered.sort_by_key(|ev| (ev.micros, ev.line));
        w.literal("Within ")?;
        w.cite(&source.path, None)?;
        w.literal(", by its own timestamps: line ")?;
        for (index, event) in ordered.iter().take(MAX_SOURCE_ORDER).enumerate() {
            if index > 0 {
                w.literal(if ordered[index - 1].micros == event.micros {
                    " = line "
                } else {
                    " < line "
                })?;
            }
            w.value(&event.line.to_string())?;
        }
        if ordered.len() > MAX_SOURCE_ORDER {
            w.literal(" and ")?;
            w.value(&(ordered.len() - MAX_SOURCE_ORDER).to_string())?;
            w.literal(" more")?;
        }
        w.literal(".\n")?;
    }
    // Across sources: only with one equal explicit zone and stated offsets for every source.
    match (zoned, bound) {
        (true, Some(bound)) => {
            let limit = i64::try_from(bound).ok()?.checked_mul(1_000_000)?;
            let (mut shown, mut ordered, mut unordered) = (0usize, 0usize, 0usize);
            let mut first_pairs: Vec<(&Source, &Event, &Source, &Event)> = Vec::new();
            for (i, a) in e.sources.iter().enumerate() {
                for b in &e.sources[i + 1..] {
                    for x in &a.events {
                        for y in &b.events {
                            budget.charge_matches(1).ok()?;
                            if (x.micros - y.micros).abs() > limit {
                                ordered += 1;
                                if shown < MAX_CROSS_PAIRS {
                                    shown += 1;
                                    first_pairs.push(if x.micros < y.micros {
                                        (a, x, b, y)
                                    } else {
                                        (b, y, a, x)
                                    });
                                }
                            } else {
                                unordered += 1;
                            }
                        }
                    }
                }
            }
            if ordered > 0 {
                w.literal("Across sources, more than the offsets apart: ")?;
                for (index, (sa, ea, sb, eb)) in first_pairs.iter().enumerate() {
                    if index > 0 {
                        w.literal("; ")?;
                    }
                    w.cite(&sa.path, Some(ea.line))?;
                    w.literal(" before ")?;
                    w.cite(&sb.path, Some(eb.line))?;
                }
                if ordered > shown {
                    w.literal(" and ")?;
                    w.value(&(ordered - shown).to_string())?;
                    w.literal(" more")?;
                }
                w.literal(".\n")?;
            }
            if unordered > 0 {
                w.literal("Not ordered across sources: ")?;
                w.value(&unordered.to_string())?;
                w.literal(" event pair(s) closer than the stated offsets allow.\n")?;
            }
        }
        _ => w.literal("No cross-source order is given by timestamps.\n")?,
    }
    w.literal("Condition: an order is given only within one source, by a counter whose increment bound to the ID field was read, or across sources separated by more than their stated clock offsets; causes are not attributed.")?;
    Some(w.text)
}

fn read_limits() -> ReadLimits {
    ReadLimits {
        files: MAX_FILES,
        file_bytes: MAX_FILE_BYTES,
        total_bytes: MAX_TOTAL_BYTES,
    }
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
    let (observed, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::Timeline, root)?;
        if !matches!(slot.payload, TaskPayload::Timeline) {
            return None;
        }
        // Only files returned in this request's turn (the current read is already noted).
        let observed = hooks.sessions.observations_since(
            cx.key,
            root,
            slot.turn,
            safe_path,
            MAX_FILES + 1,
            MAX_LINES + 1,
        );
        (observed, slot.id)
    };
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let (root_path, wording) = (Path::new(root).to_owned(), cx.wording);
    let Ok(Some(fact)) = job
        .blocking(
            ScanLimits {
                matches: MAX_WORK,
                bytes: MAX_TOTAL_BYTES as usize,
            },
            move |budget| {
                let mut evidence =
                    Evidence::open(&root_path, budget.token(), read_limits()).ok()?;
                let gathered = gather(&mut evidence, &observed, budget)?;
                let text = render(&gathered, budget, wording.max_bytes, wording.wiki)?;
                text.finish(evidence.verify_cited(&root_path)?)
            },
        )
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"incident-timeline/2",
        &[
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("timeline:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::Timeline, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

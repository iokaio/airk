// SPDX-License-Identifier: Apache-2.0
//! Bearing N24 (decision A58). After an explicit request to reconstruct an incident timeline, use
//! only lines returned in that request's turn. Timestamped events must name a zone. The hook reports
//! groups for a shared job, strictly stated offsets for distinct clocks and conservative timestamp
//! order. Differing counters are reported as unresolved because read snippets cannot establish
//! that the deployed writers share a monotonic counter for the same job. Output uses guarded tokens
//! and verified citations.

#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits, checked_i64, checked_u64},
    text::{TextFormat, live_spans},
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
/// Larger offsets leave the time evidence unresolved.
const MAX_OFFSET_SECONDS: i64 = 86_400;
const COUNTERS: [&str; 5] = ["attempts", "attempt", "generation", "seq", "sequence"];

fn safe_path(path: &str) -> bool {
    path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !secret_marker(path)
}

fn incident_path(path: &str) -> bool {
    safe_path(path) && (path.ends_with(".log") || path.ends_with(".txt"))
}

fn eligible(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_incident_timeline && returned.iter().any(|item| incident_path(&item.path))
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
        checked_i64(line.get(range)?)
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
            let fraction = &line[start..end];
            let padded = format!("{fraction:0<6}");
            micros = checked_i64(&padded[..6])?;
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
                let offset = h.checked_mul(3_600)?.checked_add(m.checked_mul(60)?)?;
                at += 6;
                Some(if *sign == b'-' { -offset } else { offset })
            }
            _ => None,
        };
        if b.get(at).is_some_and(|c| !c.is_ascii_whitespace()) {
            return None;
        }
        let seconds = days(year, month, day)
            .checked_mul(86_400)?
            .checked_add(hour.checked_mul(3_600)?)?
            .checked_add(minute.checked_mul(60)?)?
            .checked_add(second)?;
        Some((seconds.checked_mul(1_000_000)?.checked_add(micros)?, zone))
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
    job: Option<String>,
    tenant: Option<String>,
    counters: BTreeMap<&'static str, u64>,
}

fn event(line: u32, text: &str, micros: i64, zone: Option<i64>) -> Option<Event> {
    let fields = unquoted(text)?;
    let mut host = None;
    let mut job = None;
    let mut tenant = None;
    let mut counters = BTreeMap::new();
    for word in fields.split_whitespace() {
        let Some((key, value)) = word.split_once('=') else {
            continue;
        };
        let value = value.trim_end_matches([',', ';']);
        let field = match key {
            "host" => Some(&mut host),
            "job_id" => Some(&mut job),
            "tenant_id" => Some(&mut tenant),
            _ => None,
        };
        if let Some(field) = field {
            if value.is_empty()
                || value.len() > 160
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                || field.as_deref().is_some_and(|old| old != value)
            {
                return None;
            }
            *field = Some(value.to_owned());
        } else if let Some(counter) = COUNTERS.iter().find(|counter| **counter == key) {
            let count = checked_u64(value)?;
            if counters
                .insert(*counter, count)
                .is_some_and(|prior| prior != count)
            {
                return None;
            }
        }
    }
    Some(Event {
        line,
        micros,
        zone,
        host,
        job,
        tenant,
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

/// Physical lines, ignoring a trailing newline the same way the live-span reader does.
fn physical_line_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let newlines = text.bytes().filter(|&byte| byte == b'\n').count();
    if text.ends_with('\n') {
        newlines
    } else {
        newlines + 1
    }
}

fn line_text(text: &str, number: u32) -> Option<&str> {
    let index = usize::try_from(number).ok()?.checked_sub(1)?;
    let mut rest = text;
    for _ in 0..index {
        let newline = rest.find('\n')?;
        rest = &rest[newline + 1..];
    }
    if rest.is_empty() && text.ends_with('\n') {
        return None;
    }
    Some(rest.split('\n').next().unwrap_or(""))
}

/// Line numbers whose entire original text is one live Markdown span.
/// An error from the reader means this file's evidence is unavailable.
fn live_lines(text: &str, budget: &ScanBudget<'_>) -> Option<BTreeSet<usize>> {
    let lines = physical_line_count(text);
    if lines == 0 {
        return None;
    }
    let spans = live_spans(text.as_bytes(), 1..=lines, TextFormat::Markdown, budget).ok()?;
    let mut parts: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    for span in &spans {
        parts.entry(span.line).or_default().push(span.text);
    }
    let mut live = BTreeSet::new();
    for (number, texts) in parts {
        let original = line_text(text, u32::try_from(number).ok()?)?;
        if texts.len() == 1 && texts[0] == original.trim_end_matches('\r') {
            live.insert(number);
        }
    }
    Some(live)
}

fn stem(path: &str) -> &str {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    leaf.rsplit_once('.').map_or(leaf, |(stem, _)| stem)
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
        if !incident_path(path) {
            continue;
        }
        let text = evidence.load(path).ok()??;
        let live = live_lines(&text, budget)?;
        let is_log = path.ends_with(".log");
        let mut events = Vec::new();
        for item in budget.iter(lines) {
            let (&number, digest) = item.ok()?;
            let line = line_text(&text, number)?;
            if line_sha256(line) != *digest || line.len() > MAX_LINE_BYTES {
                return None;
            }
            if !live.contains(&usize::try_from(number).ok()?) {
                continue;
            }
            match if is_log { timestamp(line) } else { Stamp::None } {
                Stamp::Malformed => return None,
                Stamp::Valid(micros, zone) => {
                    events.push(event(number, line, micros, Some(zone?))?);
                    if events.len() > MAX_EVENTS {
                        return None;
                    }
                }
                Stamp::None => (),
            }
            if !is_log {
                out.lines.push(Line {
                    path: path.clone(),
                    number,
                    text: line.to_owned(),
                });
            }
        }
        if !events.is_empty() {
            let hosts: BTreeSet<&str> = events.iter().filter_map(|e| e.host.as_deref()).collect();
            let label = match hosts.into_iter().collect::<Vec<_>>().as_slice() {
                [] => stem(path).to_owned(),
                [host] if events.iter().all(|e| e.host.is_some()) => (*host).to_owned(),
                // Two hosts in one file, or some lines without the host: not one clock.
                _ => return None,
            };
            if out.sources.iter().any(|source| source.label == label) {
                return None;
            }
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

/// One complete operator-note line for a single named clock.
fn stated_offset(text: &str, label: &str) -> Option<i64> {
    let mut fields = text.split_whitespace();
    if fields.next()? != label
        || fields.next()? != "clock"
        || !matches!(fields.next()?, "offset" | "skew")
    {
        return None;
    }
    let signed = fields.next()?;
    let (sign, magnitude) = signed.split_at_checked(1)?;
    if !matches!(sign, "+" | "-") || !magnitude.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let scale = match fields.next()? {
        "s" | "sec" | "secs" | "second" | "seconds" => 1,
        "min" | "mins" | "minute" | "minutes" => 60,
        _ => return None,
    };
    let seconds = checked_i64(magnitude)?.checked_mul(scale)?;
    (fields.next().is_none() && seconds <= MAX_OFFSET_SECONDS).then_some(if sign == "-" {
        -seconds
    } else {
        seconds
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
        for item in budget.iter(&e.lines) {
            let line = item.ok()?;
            if e.sources.iter().any(|s| s.path == line.path) {
                continue;
            }
            let lower = line.text.to_ascii_lowercase();
            if !word_at(&line.text, &source.label)
                || !word_at(&lower, "clock")
                || !(word_at(&lower, "offset") || word_at(&lower, "skew"))
            {
                continue;
            }
            let offset = stated_offset(&line.text, &source.label)?;
            if offsets.insert(&source.path, (offset, line)).is_some() {
                return None;
            }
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
    // Only job IDs can join events. An explicit tenant is part of that identity.
    let mut groups = BTreeMap::new();
    for source in &e.sources {
        for item in budget.iter(&source.events) {
            let event = item.ok()?;
            if let Some(job) = event.job.as_deref() {
                groups
                    .entry((event.tenant.as_deref(), job))
                    .or_insert_with(Vec::new)
                    .push((source, event));
            }
        }
    }
    let groups: Vec<_> = groups
        .into_values()
        .filter(|members| {
            members
                .iter()
                .map(|(source, _)| &source.path)
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        })
        .collect();
    if groups.len() > MAX_GROUPS || groups.iter().any(|group| group.len() > MAX_GROUP_LINES) {
        return None;
    }
    for group in groups {
        w.literal("Events sharing one job_id value (not shown): ")?;
        for (index, (source, event)) in group.iter().enumerate() {
            if index > 0 {
                w.literal(", ")?;
            }
            w.cite(&source.path, Some(event.line))?;
        }
        w.literal(".\n")?;
        for counter in COUNTERS {
            let values: BTreeSet<_> = group
                .iter()
                .filter_map(|(_, event)| event.counters.get(counter))
                .collect();
            if values.len() > 1 {
                w.literal("  ")?;
                w.literal(counter_literal(counter))?;
                w.literal(" values differ. Their same-job ordering authority is unverified.\n")?;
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
    w.literal("Condition: timestamp order uses one source or clock separation beyond the stated offsets. Counter order and causes remain unverified.")?;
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
            incident_path,
            MAX_FILES + 1,
            MAX_LINES + 1,
        )?;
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

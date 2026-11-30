// SPDX-License-Identifier: Apache-2.0
//! N37, decision A53: who said what in read notes, before a decision or commitment is assigned.
//!
//! After an explicit `summarize_decisions` request and a completed read of Markdown or text notes,
//! the returned, hash-verified lines are scanned outside code fences for speaker turns:
//! `[Label] ...`, and `**Label**: ...` or `Label: ...` only when that label recurs. Each turn is
//! classed from closed cues, and the hook never infers approval from adjacency:
//!
//! - a decision needs an explicit opening cue (`Decision:`, `Decided:`, `Agreed:`, `Approved:`);
//! - a commitment needs a first-person singular opening (`I'll`, `I will`, `I'm going to`) with no
//!   negation; its owner is the speaker, and its due date must be one calendar-valid date;
//! - a question or proposal is never a decision or assignment;
//! - a correction or retraction applies only through an explicit `line N` reference to an earlier
//!   turn of the same speaker; a retracted turn loses its decision or assignment.
//!
//! Output names only speaker labels, dates and `path:line` references, never what was said.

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
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::path::Path;
use tokio::time::Instant;

const MAX_SPAN_LINES: usize = 400;
const MAX_TURNS: usize = 64;
const MAX_LINE_BYTES: usize = 4096;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_LABEL_CHARS: usize = 40;
const MAX_LABEL_WORDS: usize = 4;
const MAX_SIMILAR: usize = 2;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const STOP_LABELS: [&str; 50] = [
    "the",
    "it",
    "we",
    "they",
    "he",
    "she",
    "this",
    "that",
    "i",
    "you",
    "note",
    "notes",
    "nb",
    "proposal",
    "agreed",
    "decision",
    "decisions",
    "decided",
    "action",
    "actions",
    "todo",
    "update",
    "correction",
    "example",
    "warning",
    "summary",
    "date",
    "status",
    "next",
    "question",
    "answer",
    "re",
    "fyi",
    "ps",
    "important",
    "context",
    "background",
    "result",
    "results",
    "outcome",
    "attendees",
    "agenda",
    "topic",
    "item",
    "items",
    "http",
    "https",
    "see",
    "tip",
    "owner",
];
const DECISION_CUES: [&str; 4] = ["decision:", "decided:", "agreed:", "approved:"];
const COMMITMENTS: [&str; 6] = [
    "i'll ",
    "i\u{2019}ll ",
    "i will ",
    "i'm going to ",
    "i am going to ",
    "i\u{2019}m going to ",
];
const NEGATIONS: [&str; 7] = ["not", "never", "won't", "can't", "cannot", "don't", "no"];
const PROPOSALS: [&str; 9] = [
    "proposal",
    "i propose",
    "propose ",
    "suggestion",
    "i suggest",
    "suggest ",
    "what if ",
    "should we ",
    "how about ",
];
const RETRACTIONS: [&str; 5] = [
    "retracted",
    "retraction",
    "withdrawn",
    "withdrawing",
    "retracting",
];
const AMENDMENTS: [&str; 8] = [
    "correction",
    "corrected",
    "amended",
    "amendment",
    "update",
    "updated",
    "clarified",
    "clarification",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Date {
    Iso {
        year: u32,
        month: u32,
        day: u32,
    },
    DayMonth {
        day: u32,
        month: usize,
        year: Option<u32>,
    },
    Weekday(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    None,
    One(Date),
    /// Several dates, or one that is not a real calendar date.
    Unclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Decision,
    Commitment(Due),
    Question,
    Proposal,
    Statement,
    /// A correction or retraction and the earlier line it explicitly names, if any.
    Correction {
        retract: bool,
        names: Option<u32>,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Turn {
    line: u32,
    speaker: String,
    kind: Kind,
    /// A later explicit correction of this turn: its line and whether it retracts.
    changed: Option<(u32, bool)>,
}

#[derive(Debug, PartialEq)]
struct Found {
    path: String,
    span: (u32, u32),
    turns: Vec<Turn>,
    similar: Vec<(String, String)>,
}

fn is_notes(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".txt")
}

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

/// A speaker label: one to four words, each a guarded value, outside the field-word list.
fn label(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(':').trim();
    let words: Vec<&str> = text.split_whitespace().collect();
    let first = words.first()?.to_lowercase();
    (text.chars().count() <= MAX_LABEL_CHARS
        && words.len() <= MAX_LABEL_WORDS
        && text.chars().next().is_some_and(char::is_alphabetic)
        && !STOP_LABELS.contains(&first.trim_end_matches('.'))
        && !credential_like(text)
        && words
            .iter()
            .all(|word| render_token(TokenKind::Value, word).is_some()))
    .then(|| words.join(" "))
}

/// The line without a list marker or a leading timestamp.
fn body(raw: &str) -> &str {
    let mut t = raw.trim();
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(marker) {
            t = rest.trim_start();
            break;
        }
    }
    let stamp = |s: &str| {
        let inner = s.trim_matches(['[', ']']);
        !inner.is_empty()
            && inner.contains(':')
            && inner.chars().all(|c| c.is_ascii_digit() || c == ':')
    };
    if let Some((first, rest)) = t.split_once(' ')
        && stamp(first)
    {
        t = rest.trim_start().trim_start_matches("- ").trim_start();
    }
    t
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Bracket,
    Field,
}

/// A speaker-labelled line: its label, form and what follows the label.
fn speaker_line(raw: &str) -> Option<(String, Form, &str)> {
    let t = body(raw);
    if let Some(rest) = t.strip_prefix('[') {
        let end = rest.find(']')?;
        let after = &rest[end + 1..];
        if matches!(rest[..end].trim(), "x" | "X")
            || after.starts_with('(')
            || rest.starts_with('^')
            || !after.starts_with([' ', ':'])
        {
            return None;
        }
        return Some((
            label(&rest[..end])?,
            Form::Bracket,
            after.trim_start_matches([':', ' ']),
        ));
    }
    if let Some(rest) = t.strip_prefix("**") {
        let end = rest.find("**")?;
        let inner = &rest[..end];
        let after = &rest[end + 2..];
        if !inner.trim_end().ends_with(':') && !after.starts_with(':') {
            return None;
        }
        return Some((
            label(inner)?,
            Form::Field,
            after.trim_start_matches([':', ' ']),
        ));
    }
    let at = t.find(": ")?;
    Some((label(&t[..at])?, Form::Field, t[at + 2..].trim_start()))
}

fn leap(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in(month: u32, year: Option<u32>) -> u32 {
    match month {
        2 => {
            if year.is_none_or(leap) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// One date at the start of `words`: ISO, day and month, month and day, or a weekday. `Err` for a
/// date-shaped token that is not a real calendar date.
fn date_at(words: &[String]) -> Option<Result<Date, ()>> {
    let first = words.first()?;
    let b = first.as_bytes();
    if b.len() == 10 && b[4] == b'-' && b[7] == b'-' {
        let num = |s: &str| s.parse::<u32>().ok();
        let (y, m, d) = (num(&first[..4])?, num(&first[5..7])?, num(&first[8..])?);
        return Some(
            ((1..=12).contains(&m) && (1..=days_in(m, Some(y))).contains(&d))
                .then_some(Date::Iso {
                    year: y,
                    month: m,
                    day: d,
                })
                .ok_or(()),
        );
    }
    let month = |w: &str| {
        let lower = w.to_ascii_lowercase();
        MONTHS.iter().position(|m| {
            let m = m.to_ascii_lowercase();
            lower == m || ((3..=4).contains(&lower.len()) && m.starts_with(&lower))
        })
    };
    let day = |w: &str| {
        let digits = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|s| w.strip_suffix(s))
            .unwrap_or(w);
        (digits.len() <= 2)
            .then(|| digits.parse::<u32>().ok())
            .flatten()
    };
    let year = |w: Option<&String>| {
        w.filter(|y| y.len() == 4 && y.bytes().all(|c| c.is_ascii_digit()))
            .and_then(|y| y.parse().ok())
    };
    let make = |d: u32, m: usize, y: Option<u32>| {
        Some(
            (1..=days_in(m as u32 + 1, y))
                .contains(&d)
                .then_some(Date::DayMonth {
                    day: d,
                    month: m,
                    year: y,
                })
                .ok_or(()),
        )
    };
    if let Some(d) = day(first)
        && let Some(m) = words.get(1).and_then(|w| month(w))
    {
        return make(d, m, year(words.get(2)));
    }
    if let Some(m) = month(first)
        && let Some(d) = words.get(1).and_then(|w| day(w))
    {
        return make(d, m, year(words.get(2)));
    }
    let lower = first.to_ascii_lowercase();
    WEEKDAYS
        .iter()
        .position(|w| w.to_ascii_lowercase() == lower)
        .map(|w| Ok(Date::Weekday(w)))
}

/// The due date of a commitment: exactly one valid date after `by`, `before`, `due` or `no later
/// than`, and no other date anywhere in the utterance.
fn due(text: &str) -> Due {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| "()[],.;:!?\"'".contains(c))
                .to_owned()
        })
        .collect();
    let mut first_date = None;
    let mut cued = false;
    for at in 0..words.len() {
        let Some(found) = date_at(&words[at..]) else {
            continue;
        };
        let Ok(date) = found else { return Due::Unclear };
        let before = |n: usize| at.checked_sub(n).map(|i| words[i].to_ascii_lowercase());
        cued = (matches!(before(1).as_deref(), Some("by" | "before" | "due"))
            && !matches!(before(2).as_deref(), Some("not" | "never" | "except")))
            || (before(1).as_deref() == Some("than")
                && before(2).as_deref() == Some("later")
                && before(3).as_deref() == Some("no"));
        if first_date.replace(date).is_some() {
            return Due::Unclear;
        }
    }
    match (first_date, cued) {
        (None, _) => Due::None,
        (Some(one), true) => Due::One(one),
        _ => Due::Unclear,
    }
}

/// The explicit earlier line a correction names, as `line N`.
fn named_line(text: &str) -> Option<u32> {
    let mut words = text.split_whitespace();
    let mut found = None;
    while let Some(word) = words.next() {
        if !word.eq_ignore_ascii_case("line") {
            continue;
        }
        let raw = words.next()?;
        let number = raw.strip_suffix(['.', ',', ':', ';']).unwrap_or(raw);
        if !number.bytes().all(|b| b.is_ascii_digit()) || found.is_some() {
            return None;
        }
        let line = number.parse::<u32>().ok()?;
        if line == 0 {
            return None;
        }
        found = Some(line);
        if words.clone().next().is_some_and(|next| {
            next.starts_with(['-', '–', '—', '.'])
                || next.as_bytes().first().is_some_and(u8::is_ascii_digit)
                || matches!(next, "to" | "through" | "till" | "or" | "and" | "&")
        }) {
            return None;
        }
    }
    found
}

fn classify(utterance: &str) -> Kind {
    let lower = utterance
        .trim()
        .trim_start_matches(['*', '_'])
        .to_lowercase();
    if lower.starts_with(['"', '\'', '`', '\u{2018}', '\u{201c}']) {
        return Kind::Statement;
    }
    let first = lower
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or("");
    if lower
        .trim_end_matches(['*', '"', ')', ' ', '\u{201d}'])
        .ends_with('?')
    {
        return Kind::Question;
    }
    if RETRACTIONS.contains(&first) || AMENDMENTS.contains(&first) {
        return Kind::Correction {
            retract: RETRACTIONS.contains(&first),
            names: named_line(&lower),
        };
    }
    if PROPOSALS.iter().any(|cue| lower.starts_with(cue)) {
        return Kind::Proposal;
    }
    if DECISION_CUES.iter().any(|cue| lower.starts_with(cue)) {
        return Kind::Decision;
    }
    if let Some(cue) = COMMITMENTS.iter().find(|cue| lower.starts_with(*cue)) {
        let tail = lower[cue.len()..].replace('\u{2019}', "'");
        let words: Vec<_> = tail
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|w| !w.is_empty())
            .take(5)
            .collect();
        let negated = words.iter().take(3).enumerate().any(|(at, word)| {
            NEGATIONS.contains(word) && !words[at..].starts_with(&["no", "later", "than"])
        });
        if !negated {
            return Kind::Commitment(due(utterance));
        }
    }
    Kind::Statement
}

fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    if a == b {
        return false;
    }
    if a.starts_with(&b) || b.starts_with(&a) {
        return true;
    }
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if x.len() < 4 || y.len() < 4 || x.len().abs_diff(y.len()) > 2 {
        return false;
    }
    let mut row: Vec<usize> = (0..=y.len()).collect();
    for (i, cx) in x.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cy) in y.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(cx != cy));
            previous = here;
        }
    }
    row[y.len()] <= 2
}

/// A fence opener or closer: its marker character, length and whether it carries no info string.
fn fence_marker(line: &str) -> Option<(char, usize, bool)> {
    if line.starts_with("    ") || line.starts_with('\t') {
        return None;
    }
    let line = line.trim_start();
    let marker = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|c| *c == marker).count();
    (length >= 3).then(|| (marker, length, line[length..].trim().is_empty()))
}

#[derive(Debug, PartialEq)]
enum Scanned {
    Turns(Found),
    Over,
}

fn scan(path: &str, text: &str, numbers: &[u32], budget: &ScanBudget<'_>) -> Option<Scanned> {
    let first = *numbers.first()?;
    let last = *numbers.last()?;
    if numbers.len() > MAX_SPAN_LINES {
        return Some(Scanned::Over);
    }
    if first == 0 || last.checked_sub(first)? as usize + 1 != numbers.len() {
        return None;
    }
    let mut open: Option<(char, usize)> = None;
    let mut candidates: Vec<(u32, String, Form, Kind)> = Vec::new();
    for (index, raw) in text.split('\n').take(last as usize).enumerate() {
        let number = index as u32 + 1;
        budget.charge_bytes(raw.len()).ok()?;
        let raw = raw.trim_end_matches('\r');
        let trimmed = raw.trim_start_matches('\u{feff}').trim_start();
        if (index == 0 && matches!(trimmed.trim_end(), "---" | "+++"))
            || raw.contains("<!--")
            || raw.contains("-->")
            || trimmed.starts_with('<')
        {
            return None;
        }
        let outside = match (open, fence_marker(raw)) {
            (None, Some((marker, length, _))) => {
                open = Some((marker, length));
                false
            }
            (Some((marker, length)), Some((m, l, bare))) if m == marker && l >= length && bare => {
                open = None;
                false
            }
            (Some(_), _) => false,
            (None, None) => true,
        };
        if number < first {
            continue;
        }
        budget.charge_matches(1).ok()?;
        if raw.len() > MAX_LINE_BYTES {
            return Some(Scanned::Over);
        }
        if !outside || raw.starts_with("    ") || raw.starts_with('\t') || trimmed.starts_with('>')
        {
            continue;
        }
        if let Some((speaker, form, rest)) = speaker_line(raw) {
            candidates.push((number, speaker, form, classify(rest)));
            if candidates.len() > MAX_TURNS {
                return Some(Scanned::Over);
            }
        }
    }
    let recurs = |name: &str| {
        candidates
            .iter()
            .filter(|c| c.2 == Form::Field && c.1 == name)
            .count()
            >= 2
    };
    let mut turns: Vec<Turn> = candidates
        .iter()
        .filter(|(_, speaker, form, _)| *form == Form::Bracket || recurs(speaker))
        .map(|(line, speaker, _, kind)| Turn {
            line: *line,
            speaker: speaker.clone(),
            kind: *kind,
            changed: None,
        })
        .collect();
    // A correction applies only to the earlier line it names, when that is the same speaker's turn.
    let links: Vec<(usize, u32, bool)> = turns
        .iter()
        .filter_map(|turn| match turn.kind {
            Kind::Correction {
                retract,
                names: Some(target),
            } => {
                let at = turns.iter().position(|t| {
                    t.line == target
                        && t.line < turn.line
                        && t.speaker == turn.speaker
                        && !matches!(t.kind, Kind::Correction { .. })
                })?;
                Some((at, turn.line, retract))
            }
            _ => None,
        })
        .collect();
    for (at, line, retract) in links {
        if turns[at].changed.is_some() {
            return None;
        }
        turns[at].changed = Some((line, retract));
    }
    let mut speakers: Vec<&str> = Vec::new();
    for turn in &turns {
        if !speakers.contains(&turn.speaker.as_str()) {
            speakers.push(&turn.speaker);
        }
    }
    let mut pairs = Vec::new();
    'pairs: for (at, a) in speakers.iter().enumerate() {
        for b in budget.iter(&speakers[at + 1..]) {
            let b = b.ok()?;
            if similar(a, b) {
                pairs.push(((*a).to_owned(), (*b).to_owned()));
                if pairs.len() == MAX_SIMILAR {
                    break 'pairs;
                }
            }
        }
    }
    Some(Scanned::Turns(Found {
        path: path.to_owned(),
        span: (first, last),
        turns,
        similar: pairs,
    }))
}

// ---------------------------------------------------------------------------------------------
// Rendering.

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

fn push_date(text: &mut FactText, date: Date) -> Option<()> {
    match date {
        Date::Iso { year, month, day } => text.push(&render_token(
            TokenKind::Value,
            &format!("{year:04}-{month:02}-{day:02}"),
        )?),
        Date::DayMonth { day, month, year } => {
            text.push(&render_token(TokenKind::Value, &day.to_string())?)?;
            text.literal(" ")?;
            text.literal(MONTHS[month])?;
            if let Some(year) = year {
                text.literal(" ")?;
                text.push(&render_token(TokenKind::Value, &year.to_string())?)?;
            }
            Some(())
        }
        Date::Weekday(day) => text.literal(WEEKDAYS[day]),
    }
}

fn render(found: &Found, style: Style) -> Option<FactText> {
    let material = found
        .turns
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Statement))
        .count();
    if found.turns.len() < 2 && material == 0 {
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
    let who = |text: &mut FactText, name: &str| -> Option<()> {
        text.literal("`")?;
        // A label is dynamic text: each of its words is a guarded value.
        for (n, word) in name.split(' ').enumerate() {
            if n > 0 {
                text.literal(" ")?;
            }
            text.push(&render_token(TokenKind::Value, word)?)?;
        }
        text.literal("`")
    };
    let cite = |text: &mut FactText, line: u32| -> Option<()> {
        text.push(&render_citation(&found.path, at(line), cite_style)?)
    };
    text.literal("Who said what in ")?;
    let (first, last) = found.span;
    text.push(&render_citation(
        &found.path,
        Some(LineAnchor {
            first: u64::from(first),
            through: Some(u64::from(last)),
            outside: false,
        }),
        cite_style,
    )?)?;
    if style.prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
    text.literal(":")?;
    let mut statements: Vec<(&str, Vec<u32>)> = Vec::new();
    for turn in &found.turns {
        let retracted = matches!(turn.changed, Some((_, true)));
        let amended = matches!(turn.changed, Some((_, false)));
        match turn.kind {
            Kind::Statement if turn.changed.is_none() => {
                match statements
                    .iter_mut()
                    .find(|(name, _)| *name == turn.speaker)
                {
                    Some((_, lines)) => lines.push(turn.line),
                    None => statements.push((&turn.speaker, vec![turn.line])),
                }
                continue;
            }
            Kind::Correction { names: Some(_), .. }
                if found
                    .turns
                    .iter()
                    .any(|t| matches!(t.changed, Some((l, _)) if l == turn.line)) =>
            {
                continue;
            }
            _ => {}
        }
        text.literal("\n- ")?;
        let label: &'static str = match turn.kind {
            Kind::Decision => "decision stated by ",
            Kind::Commitment(_) => "commitment by ",
            Kind::Question => "question by ",
            Kind::Proposal => "proposal by ",
            Kind::Statement => "statement by ",
            Kind::Correction { retract: true, .. } => "retraction by ",
            Kind::Correction { retract: false, .. } => "correction by ",
        };
        text.literal(label)?;
        who(&mut text, &turn.speaker)?;
        text.literal(" at ")?;
        cite(&mut text, turn.line)?;
        if retracted {
            text.literal(": withdrawn by its speaker at ")?;
            cite(&mut text, turn.changed?.0)?;
            text.literal(", so it is not a decision or assignment")?;
            continue;
        }
        if amended {
            text.literal(": changed by a later correction at ")?;
            cite(&mut text, turn.changed?.0)?;
            text.literal(", so its owner and date are not repeated")?;
            continue;
        }
        match turn.kind {
            Kind::Commitment(due) => {
                text.literal(": owner ")?;
                who(&mut text, &turn.speaker)?;
                match due {
                    Due::One(date) => {
                        text.literal(", due ")?;
                        push_date(&mut text, date)?;
                    }
                    Due::None => text.literal(", no due date stated")?,
                    Due::Unclear => text.literal(", no single valid due date stated")?,
                }
            }
            Kind::Question | Kind::Proposal => text.literal(" (not a decision or assignment)")?,
            Kind::Correction { names: None, .. } => {
                text.literal(" (names no earlier line; not applied)")?
            }
            Kind::Correction { .. } => {
                text.literal(" (does not name an earlier turn of this speaker; not applied)")?
            }
            _ => {}
        }
    }
    for (name, lines) in statements {
        text.literal("\n- statements by ")?;
        who(&mut text, name)?;
        text.literal(" at ")?;
        for (n, line) in lines.iter().enumerate() {
            if n > 0 {
                text.literal(", ")?;
            }
            cite(&mut text, *line)?;
        }
    }
    for (a, b) in &found.similar {
        text.literal("\n- speakers ")?;
        who(&mut text, a)?;
        text.literal(" and ")?;
        who(&mut text, b)?;
        text.literal(" have similar labels; they are kept distinct")?;
    }
    text.literal("\nOnly explicit decision cues and first-person commitments are attributed; a question or proposal establishes no approval.")?;
    Some(text)
}

// ---------------------------------------------------------------------------------------------
// Resolution and delivery.

fn prepare(
    root: &Path,
    doc: &str,
    observed: &[Observation],
    style: Style,
    budget: &ScanBudget<'_>,
) -> Option<Option<VerifiedFact>> {
    let mut evidence = Evidence::open(
        root,
        budget.token(),
        ReadLimits {
            files: 1,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: MAX_FILE_BYTES,
        },
    )
    .ok()?;
    let text = evidence.load(doc).ok()??;
    let spanned: Vec<Observation> = observed.iter().filter(|o| o.path == doc).cloned().collect();
    let numbers: Vec<u32> = generated::observed_lines(&text, &spanned)?
        .into_iter()
        .collect();
    let Scanned::Turns(found) = scan(doc, &text, &numbers, budget)? else {
        return Some(None);
    };
    let Some(fact) = render(&found, style) else {
        return Some(None);
    };
    let verified = evidence.verify_cited(root)?;
    Some(fact.finish(verified))
}

/// Whether this event may start: the switch, an open request and a ranged notes read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_speaker_attribution && requested && notes_of(returned).is_some()
}

/// The first returned range of a Markdown or text file.
fn notes_of(returned: &[Observation]) -> Option<&str> {
    returned
        .iter()
        .find(|o| {
            is_notes(&o.path)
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
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::SpeakerAttribution, root)?;
        if slot.payload != &TaskPayload::SpeakerAttribution || !admitted(cx.s, true, returned) {
            return None;
        }
        slot.id
    };
    let doc = notes_of(returned)?.to_owned();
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
    let (root_path, observed) = (Path::new(root).to_owned(), returned.to_vec());
    let Ok(Some(Some(fact))) = job
        .blocking(
            ScanLimits {
                matches: MAX_SPAN_LINES + MAX_TURNS * (MAX_TURNS - 1) / 2,
                bytes: MAX_FILE_BYTES as usize,
            },
            move |budget| prepare(&root_path, &doc, &observed, style, budget),
        )
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"speaker-attribution/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("attribution:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::SpeakerAttribution, root)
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

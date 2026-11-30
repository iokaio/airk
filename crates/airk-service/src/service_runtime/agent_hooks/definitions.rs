// SPDX-License-Identifier: Apache-2.0
//! N19, decision A27: where a specification term is defined, and what each definition's status is.
//!
//! After an explicit `define_term` request and a completed read of a Markdown document, the sites
//! that define that exact term are listed from the document that was read and at most six more
//! Markdown files the index returns for the term. A site is one of four syntactic shapes: a
//! heading containing the term, a bold or italic lead (`**term**:`, `**term** means`), a glossary
//! table row whose first cell is the term, or a sentence "X is ...", "X means ..." or "X are ...
//! only when". Each site gets the status marker of its own section, the lines between the nearest
//! heading at or above the site and the next heading: a complete `Status: word` line, a bare
//! `Accepted`, `Proposed`, `Superseded [by ...]`, `Deprecated` or `Draft` line, or a `Decided
//! <date>` line. A marker in another section, or two different markers in one section, gives no
//! status. Fenced code (by fence character and length) and HTML comments are skipped. A site inside
//! an "Open questions" section is also labelled open.
//!
//! Output holds paths, lines and closed status words, never what a definition says. It names an
//! accepted site only when exactly one site carries an accepted marker; otherwise it says that the
//! term has several unlabelled definitions and chooses none. Fewer than two sites, no marker, an
//! unreadable or stale file (the document read and every scanned file are rechecked), a search
//! reply that is capped, partial or lists a credential-shaped or more than six other Markdown paths,
//! or more than `MAX_SITES` sites delivers nothing. Files are read through the rooted reader of
//! decision A21. Definitions that exist only in earlier revisions are out of scope: they need the
//! revision-history reader.

use super::budget::{Resolution, ScanBudget, ScanLimits, StopToken};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::evidence::{Evidence, ReadLimits};
use super::render::{CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token};
use super::{Context, HookReason, HookReply, admit_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::{
    hook::Observation,
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::FIND_SCHEMA,
};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tokio::time::Instant;

const MAX_EXTRA_DOCS: usize = 6;
const MAX_SITES: usize = 8;
const SEARCH_LIMIT: usize = 32;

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

#[derive(Default)]
struct Scan {
    sites: Vec<u32>,
    markers: Vec<(u32, Status)>,
    /// Inclusive line ranges of "Open questions" sections.
    open: Vec<(u32, u32)>,
    headings: Vec<u32>,
}

impl Scan {
    /// The marker of the site's own section, nearest above on a tie; none when that section holds
    /// different statuses.
    fn scoped(&self, line: u32) -> Option<(u32, Status)> {
        let start = self.headings.iter().copied().rfind(|h| *h <= line).unwrap_or(0);
        let end = self.headings.iter().copied().find(|h| *h > line).unwrap_or(u32::MAX);
        let inside: Vec<(u32, Status)> =
            self.markers.iter().copied().filter(|(at, _)| (start..end).contains(at)).collect();
        let first = inside.first()?.1;
        inside.iter().all(|(_, status)| *status == first).then_some(())?;
        nearest(&inside, line)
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
        if (start == 0 || !word_byte(bytes[start - 1])) && (end == bytes.len() || !word_byte(bytes[end])) {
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

/// The text of a list item or quotation without its marker.
pub(super) fn block_text(line: &str) -> &str {
    let mut text = line.trim();
    loop {
        if let Some(rest) = text.strip_prefix("> ") {
            text = rest.trim_start();
        } else if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| text.strip_prefix(m)) {
            text = rest.trim_start();
        } else {
            let digits = text.bytes().take_while(u8::is_ascii_digit).count();
            match text[digits..].strip_prefix(['.', ')']).and_then(|rest| rest.strip_prefix(' ')) {
                Some(rest) if (1..=3).contains(&digits) => text = rest.trim_start(),
                _ => return text,
            }
        }
    }
}

fn plain(text: &str) -> &str {
    text.trim()
        .trim_matches(|c| "*_`\"'“”‘’".contains(c))
        .trim_end_matches(':')
        .trim()
}

fn table_site(line: &str, term: &str) -> bool {
    let inner = line.trim().trim_start_matches('|');
    let inner = inner.replace("\\|", "\u{1}");
    let cells: Vec<&str> = inner.trim_end_matches('|').split('|').collect();
    cells.len() >= 2 && plain(cells[0]).eq_ignore_ascii_case(term)
}

fn lead_site(body: &str, term: &str) -> bool {
    ["**", "__", "*", "_"].iter().any(|delimiter| {
        let Some(rest) = body.strip_prefix(delimiter) else {
            return false;
        };
        let Some(end) = rest.find(delimiter) else {
            return false;
        };
        let (inner, after) = (&rest[..end], rest[end + delimiter.len()..].trim_start());
        let after = after.to_ascii_lowercase();
        plain(inner).eq_ignore_ascii_case(term)
            && (inner.trim_end().ends_with(':')
                || after.starts_with(':')
                || ["means ", "is ", "are "].iter().any(|verb| after.starts_with(verb)))
    })
}

fn sentence_site(body: &str, term: &str) -> bool {
    body.split(". ").any(|sentence| {
        let normal: String = sentence
            .chars()
            .filter(|c| !"*`\"“”‘’".contains(*c))
            .collect::<String>()
            .to_ascii_lowercase();
        let mut text = normal.trim();
        for article in ["a ", "an ", "the "] {
            if let Some(rest) = text.strip_prefix(article) {
                text = rest;
                break;
            }
        }
        let Some(rest) = text.strip_prefix(term).filter(|r| r.starts_with(' ')) else {
            return false;
        };
        let rest = rest.trim_start();
        let content = |verb: &str| {
            rest.strip_prefix(verb)
                .is_some_and(|tail| tail.trim().trim_end_matches('.').chars().any(char::is_alphanumeric))
        };
        content("is ") || content("means ") || (content("are ") && text.contains(" only when"))
    })
}

fn is_site(line: &str, heading: Option<(usize, &str)>, term: &str) -> bool {
    if let Some((_, text)) = heading {
        return has_term(text, term);
    }
    if line.starts_with('|') {
        return table_site(line, term);
    }
    let body = block_text(line);
    lead_site(body, term) || sentence_site(body, term)
}

/// A date after "decided": `2026-11-20`, `20 Nov 2026` or `Nov 20, 2026`.
fn dated(after: &str) -> bool {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let mut tokens = after
        .split_whitespace()
        .map(|t| t.trim_matches(|c: char| ",.;:()".contains(c)))
        .skip_while(|t| *t == "on" || t.is_empty());
    let (Some(first), second) = (tokens.next(), tokens.next().unwrap_or("")) else {
        return false;
    };
    let digits = |t: &str, max: usize| (1..=max).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    let month = |t: &str| t.len() >= 3 && t.bytes().all(|b| b.is_ascii_lowercase()) && MONTHS.contains(&&t[..3]);
    let iso = first.len() == 10
        && first.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    iso || (digits(first, 2) && month(second)) || (month(first) && digits(second, 4))
}

pub(super) fn marker(line: &str) -> Option<Status> {
    let text = block_text(line).trim_start_matches('#');
    let cleaned = text.to_ascii_lowercase().replace(['*', '_', '`'], "");
    let cleaned = cleaned.trim();
    // The whole line must be the status: a trailing question mark or qualifier is not a decision.
    if let Some(rest) = cleaned.strip_prefix("status:") {
        let rest = rest.trim().trim_end_matches('.').trim();
        if rest.starts_with("superseded by ") {
            return Some(Status::Superseded);
        }
        return Status::of(rest);
    }
    if cleaned.starts_with("superseded by ") {
        return Some(Status::Superseded);
    }
    if let Some(status) = Status::of(cleaned.trim_end_matches(['.', ':']).trim()) {
        return Some(status);
    }
    let after = cleaned.strip_prefix("decided")?;
    (after.starts_with(char::is_whitespace) && dated(after)).then_some(Status::Decided)
}

/// An opening or closing code fence: its character, run length and the text after the run.
fn fence_run(line: &str) -> Option<(char, usize, &str)> {
    let text = line.trim_start();
    let ch = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = text.chars().take_while(|c| *c == ch).count();
    (run >= 3).then(|| (ch, run, &text[run..]))
}

fn scan(text: &str, term: &str) -> Scan {
    let idle = AtomicBool::new(false);
    scan_until(text, term, StopToken::new(&idle, None), usize::MAX).unwrap_or_default()
}

/// A scan that stops, delivering nothing, on cancellation, the deadline or past `max_sites` sites.
fn scan_until(text: &str, term: &str, token: StopToken<'_>, max_sites: usize) -> Option<Scan> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Scan::default();
    let mut fenced: Option<(char, usize)> = None;
    let mut comment = false;
    let mut open: Option<(usize, u32)> = None;
    for (index, raw) in lines.iter().enumerate() {
        token.checkpoint().ok()?;
        let number = index as u32 + 1;
        let line = raw.trim();
        if let Some((ch, len)) = fenced {
            if fence_run(raw).is_some_and(|(c, n, rest)| c == ch && n >= len && rest.trim().is_empty()) {
                fenced = None;
            }
            continue;
        }
        if comment {
            comment = !line.contains("-->");
            continue;
        }
        if let Some(rest) = line.strip_prefix("<!--") {
            comment = !rest.contains("-->");
            continue;
        }
        if let Some((ch, len, rest)) = fence_run(raw)
            && !(ch == '`' && rest.contains('`'))
        {
            fenced = Some((ch, len));
            continue;
        }
        let head = heading(line);
        if head.is_some() {
            found.headings.push(number);
        }
        if let Some((level, title)) = head {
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
        if let Some(status) = marker(line) {
            found.markers.push((number, status));
        }
        if is_site(line, head, term) {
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

/// The marker nearest to `line`; the one above it when two are equally near.
pub(super) fn nearest(markers: &[(u32, Status)], line: u32) -> Option<(u32, Status)> {
    markers
        .iter()
        .copied()
        .min_by_key(|(at, _)| (at.abs_diff(line), *at > line))
}

/// Every status marker and the "Open questions" line ranges of a document, outside code fences.
/// Sibling fact readers (decision A28) reuse this reader instead of keeping their own.
pub(super) type Markers = Vec<(u32, Status)>;

pub(super) fn statuses(text: &str) -> (Markers, Vec<(u32, u32)>) {
    let found = scan(text, "\u{1}");
    (found.markers, found.open)
}

/// The definition-site lines of a lowercase `term` in a document, outside code fences. Sibling
/// fact readers (decision A31) reuse this reader instead of keeping their own.
pub(super) fn sites(text: &str, term: &str) -> Vec<u32> {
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
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc_path).cloned().collect();
    let term = term.to_ascii_lowercase();
    let doc = files.load(&doc_path).ok()??;
    budget.charge_bytes(doc.len()).ok()?;
    generated::observed_lines(&doc, &observed)?;
    let mut total = 0;
    let mut scanned = Vec::new();
    let first = scan_until(&doc, &term, token, MAX_SITES)?;
    total += first.sites.len();
    scanned.push((doc_path.clone(), first));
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
        budget.charge_bytes(text.len()).ok()?;
        let found = scan_until(&text, &term, token, MAX_SITES)?;
        total += found.sites.len();
        if total > MAX_SITES {
            return None;
        }
        scanned.push((path.clone(), found));
    }
    let mut rows = Vec::new();
    for (path, found) in &scanned {
        for line in &found.sites {
            rows.push(Row {
                path: path.clone(),
                line: *line,
                marker: found.scoped(*line),
                open: found.open.iter().find(|(s, e)| (*s..=*e).contains(line)).map(|(s, _)| *s),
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

fn render(rows: &[Row], term: &str, shown: &Settings) -> Option<FactText> {
    let cite = |path: &str, line: u32| {
        render_citation(
            path,
            Some(LineAnchor { first: u64::from(line), through: None, outside: false }),
            shown.style,
        )
    };
    let files = rows.iter().map(|row| row.path.as_str()).collect::<BTreeSet<_>>().len();
    let mut text = FactText::new(shown.limit);
    text.literal("Definitions of `")?;
    // The term is one to three plain words; each is a guarded value, joined by fixed spaces.
    for (index, word) in term.split(' ').enumerate() {
        if index > 0 {
            text.literal(" ")?;
        }
        text.push(&render_token(TokenKind::Value, word)?)?;
    }
    text.literal("`")?;
    if shown.prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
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
        text.literal(if first { "\nLabelled: open " } else { "; open " })?;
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
        _ => text.literal("\nNone chosen: the term has several unlabelled definitions.")?,
    }
    Some(text)
}

/// The Markdown files, other than the one read, that a complete text search of the index returned;
/// none when the reply is capped or partial, or names a path that may not be shown or read.
fn indexed_markdown(reply: &Value, read: &str) -> Option<Vec<String>> {
    let results = reply.get("results")?.as_array()?;
    let number = |key: &str| reply.get(key)?.as_u64();
    if number("total")? > results.len() as u64
        || number("dropped")? != 0
        || reply.get("limit_reached").is_some_and(|v| !v.is_null())
    {
        return None;
    }
    let mut found: Vec<String> = Vec::new();
    for path in results.iter().filter_map(|item| item.get("path")?.as_str()) {
        if path == read || !is_prose(path) {
            continue;
        }
        if !clean(path) {
            return None;
        }
        if !found.iter().any(|known| known == path) {
            found.push(path.to_owned());
        }
    }
    (found.len() <= MAX_EXTRA_DOCS).then_some(found)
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
    let ticket = cx.ticket.as_ref()?;
    let (term, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::Definition, root)?;
        let TaskPayload::Definition(term) = slot.payload else {
            return None;
        };
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, Some(term), returned) {
            return None;
        }
        (term.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, Duration::from_millis(100)) else {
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
    arguments.insert("limit".into(), json!(SEARCH_LIMIT));
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(false));
    let remaining = cutoff.saturating_duration_since(Instant::now());
    let Ok(Some(response)) = job
        .search(Box::pin(read_within(cx, index, "airk_find_code", arguments, remaining)))
        .await
    else {
        return nothing();
    };
    let Some(reply) = tool_reply(&response, FIND_SCHEMA) else {
        return nothing();
    };
    let Some(extra) = indexed_markdown(&reply, &read) else {
        return nothing();
    };
    let root_path = Path::new(root).to_owned();
    let returned = returned.to_vec();
    let shown = Settings {
        style: if cx.wording.wiki { CitationStyle::Wiki } else { CitationStyle::Code },
        prefix: cx.wording.prefix,
        limit: cx.wording.max_bytes,
    };
    let name = term.clone();
    let Ok(Some(prepared)) = job
        .blocking(
            ScanLimits {
                matches: MAX_EXTRA_DOCS + 1 + MAX_SITES,
                bytes: MAX_DOC_BYTES as usize * (MAX_EXTRA_DOCS + 1),
            },
            move |budget| prepare(&root_path, &shown, &name, &returned, &extra, budget),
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

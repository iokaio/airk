// SPDX-License-Identifier: Apache-2.0
//! N19, decision A27: where a specification term is defined, and what each definition's status is.
//!
//! After an explicit `define_term` request and a completed read of a Markdown document, the sites
//! that define that exact term are listed from the document that was read and at most six more
//! Markdown files the index returns for the term. A site is one of four syntactic shapes: a
//! heading containing the term, a bold or italic lead (`**term**:`, `**term** means`), a glossary
//! table row whose first cell is the term, or a sentence "X is ...", "X means ..." or "X are ...
//! only when". Each site gets the nearest status marker of its own document: a `Status: word` line,
//! a bare `Accepted`, `Proposed`, `Superseded [by ...]`, `Deprecated` or `Draft` line, or a dated
//! `Decided <date>` line; a site inside an "Open questions" section is also labelled open.
//!
//! Output holds paths, lines and closed status words, never what a definition says. It names an
//! accepted site only when exactly one site carries an accepted marker; otherwise it says that the
//! term has several unlabelled definitions and chooses none. Fewer than two sites, no marker, an
//! unreadable or stale file, or more than `MAX_SITES` sites delivers nothing. Definitions that exist
//! only in earlier revisions are out of scope: they need the revision-history reader.

use super::claims::{MAX_DOC_BYTES, Tree, head_commit, is_prose, safe_path};
use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings, tools::FIND_SCHEMA};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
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
    if let Some(rest) = cleaned.strip_prefix("status:") {
        let word: String = rest.trim_start().chars().take_while(char::is_ascii_alphabetic).collect();
        return Status::of(&word);
    }
    if cleaned.starts_with("superseded by ") {
        return Some(Status::Superseded);
    }
    if let Some(status) = Status::of(cleaned.trim_end_matches(['.', ':']).trim()) {
        return Some(status);
    }
    let mut from = 0;
    while let Some(found) = cleaned[from..].find("decided") {
        let (start, end) = (from + found, from + found + "decided".len());
        if (start == 0 || !word_byte(cleaned.as_bytes()[start - 1]))
            && cleaned.as_bytes().get(end).is_none_or(|b| !word_byte(*b))
            && dated(&cleaned[end..])
        {
            return Some(Status::Decided);
        }
        from = end;
    }
    None
}

fn scan(text: &str, term: &str) -> Scan {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Scan::default();
    let mut fenced = false;
    let mut open: Option<(usize, u32)> = None;
    for (index, raw) in lines.iter().enumerate() {
        let number = index as u32 + 1;
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let head = heading(line);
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
        }
    }
    if let Some((_, start)) = open {
        found.open.push((start, lines.len() as u32));
    }
    found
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

struct Prepared {
    worktree: PathBuf,
    text: String,
}

fn prepare(
    root: &Path,
    wiki: bool,
    prefix: bool,
    term: &str,
    returned: &[Observation],
    extra: &[String],
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let mut tree = Tree::new(root, cancel)?;
    let doc_path = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc_path).cloned().collect();
    let term = term.to_ascii_lowercase();
    let doc = tree.read(&doc_path, MAX_DOC_BYTES)?;
    generated::observed_lines(&doc, &observed)?;
    let mut scanned = vec![(doc_path.clone(), scan(&doc, &term))];
    let mut seen = BTreeSet::from([doc_path.clone()]);
    for path in extra {
        if !seen.insert(path.clone()) {
            continue;
        }
        if seen.len() > MAX_EXTRA_DOCS + 1 || !is_prose(path) || !safe_path(path) {
            return None;
        }
        // A listed file that cannot be read would leave the set of definitions incomplete.
        let text = tree.read(path, MAX_DOC_BYTES)?;
        scanned.push((path.clone(), scan(&text, &term)));
    }
    let mut rows = Vec::new();
    for (path, found) in &scanned {
        for line in &found.sites {
            rows.push(Row {
                path: path.clone(),
                line: *line,
                marker: nearest(&found.markers, *line),
                open: found.open.iter().find(|(s, e)| (*s..=*e).contains(line)).map(|(s, _)| *s),
            });
        }
    }
    if rows.len() < 2 || rows.len() > MAX_SITES || rows.iter().all(|row| row.marker.is_none()) || tree.over {
        return None;
    }
    let cited: BTreeSet<&str> = rows.iter().map(|row| row.path.as_str()).collect();
    if !tree.current(&cited.iter().copied().collect::<Vec<_>>()) {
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
    let mut text = format!(
        "Definitions of `{term}`{label}: {} sites in {} files.",
        rows.len(),
        cited.len()
    );
    for row in &rows {
        text.push_str(&format!("\n- {}", p(&row.path, row.line)));
        match row.marker {
            Some((at, status)) => text.push_str(&format!(" {} (marker {})", status.word(), p(&row.path, at))),
            None => text.push_str(" no status marker"),
        }
        if let Some(at) = row.open {
            text.push_str(&format!("; inside open questions ({})", p(&row.path, at)));
        }
    }
    let mut labelled = Vec::new();
    for word in ["superseded", "proposed", "draft", "deprecated"] {
        let sites: Vec<String> = rows
            .iter()
            .filter(|row| row.marker.is_some_and(|(_, status)| status.word() == word))
            .map(|row| p(&row.path, row.line))
            .collect();
        if !sites.is_empty() {
            labelled.push(format!("{word} {}", sites.join(", ")));
        }
    }
    let open: Vec<String> = rows.iter().filter(|row| row.open.is_some()).map(|row| p(&row.path, row.line)).collect();
    if !open.is_empty() {
        labelled.push(format!("open {}", open.join(", ")));
    }
    if !labelled.is_empty() {
        text.push_str(&format!("\nLabelled: {}.", labelled.join("; ")));
    }
    let accepted: Vec<&Row> = rows
        .iter()
        .filter(|row| row.open.is_none() && row.marker.is_some_and(|(_, status)| status.accepted()))
        .collect();
    match accepted.as_slice() {
        [only] => text.push_str(&format!("\nAccepted: {}, the only site with an accepted marker.", p(&only.path, only.line))),
        _ => text.push_str("\nNone chosen: the term has several unlabelled definitions."),
    }
    Some(Prepared { worktree, text })
}

/// The Markdown files, other than the one read, that a text search of the index returned.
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
    found.truncate(MAX_EXTRA_DOCS);
    found
}

/// Whether this event may start a definition lookup: the switch, an open request and a prose read.
fn admitted(settings: &AssistSettings, term: Option<&str>, returned: &[Observation]) -> bool {
    settings.fact_term_definitions
        && term.is_some()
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
    let term = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let term = hooks.sessions.definition_check(cx.key, root);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, term, returned) {
            return None;
        }
        term?.to_owned()
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let read = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let mut arguments = Map::new();
    arguments.insert("query".into(), json!(term));
    arguments.insert("kind".into(), json!("text"));
    arguments.insert("limit".into(), json!(SEARCH_LIMIT));
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(false));
    let remaining = deadline.saturating_duration_since(Instant::now());
    let Some(response) = read_within(cx, index, "airk_find_code", arguments, remaining).await else {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    };
    let Some(reply) = tool_reply(&response, FIND_SCHEMA) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let extra = indexed_markdown(&reply, &read);
    let (root_path, returned, wording) = (Path::new(root).to_owned(), returned.to_vec(), (cx.wording.wiki, cx.wording.prefix));
    let name = term.clone();
    let prepared = match generated::run(&gate, format!("{:?}", cx.key), deadline, move |cancel| {
        prepare(&root_path, wording.0, wording.1, &name, &returned, &extra, cancel)
    })
    .await
    {
        generated::Run::Done(Some(prepared)) => prepared,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let digest = framed_digest(
        b"term-definition/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    let fact = format!("definitions:{digest}");
    Some(Ok(admit_legacy_after_read(cx, &fact, prepared.text, deadline, |sessions| {
        sessions.definition_check(cx.key, root) == Some(term.as_str())
    })))
}

#[cfg(test)]
mod tests;

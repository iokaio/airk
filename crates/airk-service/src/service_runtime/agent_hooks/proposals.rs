// SPDX-License-Identifier: Apache-2.0
//! N6, decision A28: which decisions a design proposal rests on, and what each one's status is.
//!
//! After an explicit `review_proposal` request and a completed read of a Markdown document, the
//! decisions the document names are resolved: at most six ADR or decision identifiers ("ADR 0028",
//! "Decision A14") or relative links to decision files. Each identifier is found through the
//! index's own text search, then read from the working folder. A decision is the heading, or the
//! leading identifier of a line, that names it, together with the section below it. Its status is
//! the nearest marker of the shared N19 reader inside that section, and an "Open questions"
//! section is labelled open. An explicit exception line in the same section is listed, and the
//! backticked code identifier of an invariant line in an accepted decision is looked up as a
//! definition (at most four lookups) to name the implementation that relies on it.
//!
//! Output holds identifiers, paths, lines and closed status words, never decision prose. A
//! superseded decision is labelled as unable to block. When no cited decision resolves, none has a
//! status marker, or any file is unreadable, stale or over a bound, nothing is delivered.

use super::claims::{MAX_DOC_BYTES, Tree, head_commit, is_prose, safe_path};
use super::definitions::{Status, block_text, has_term, heading, nearest, statuses, word_byte};
use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings, tools::FIND_SCHEMA};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tokio::time::Instant;

const MAX_DECISIONS: usize = 6;
const MAX_LOOKUPS: usize = 4;
const MAX_CANDIDATES: usize = 4;
const MAX_EXCEPTIONS: usize = 2;
const MAX_INVARIANTS: usize = 2;
const SEARCH_LIMIT: usize = 16;
const INVARIANT_WORDS: [&str; 10] = [
    "must",
    "never",
    "always",
    "only",
    "shall",
    "invariant",
    "require",
    "requires",
    "required",
    "cannot",
];
const SECRET_MARKERS: [&str; 10] = [
    "secret",
    "passw",
    "token",
    "credential",
    "apikey",
    "api_key",
    "private_key",
    "bearer",
    "sk-",
    "akia",
];

/// The decision identifiers in a line, as `(byte offset, canonical form)`: `ADR 0028` or
/// `Decision A14`, never a longer word or number.
fn cites(line: &str) -> Vec<(usize, String)> {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut found = Vec::new();
    for (word, adr) in [("adr", true), ("decision", false)] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let (start, end) = (from + at, from + at + word.len());
            from = end;
            if (start > 0 && word_byte(bytes[start - 1]))
                || !matches!(bytes.get(end), Some(b' ' | b'-'))
            {
                continue;
            }
            let mut at = end + 1;
            let mut letter = String::new();
            if !adr
                && bytes.get(at).is_some_and(u8::is_ascii_lowercase)
                && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
            {
                letter.push(bytes[at].to_ascii_uppercase() as char);
                at += 1;
            }
            let digits = bytes[at..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let sized = if adr {
                (2..=5).contains(&digits)
            } else {
                (1..=3).contains(&digits)
            };
            if !sized || bytes.get(at + digits).is_some_and(|b| word_byte(*b)) {
                continue;
            }
            let number = &lower[at..at + digits];
            found.push((
                start,
                if adr {
                    format!("ADR {number}")
                } else {
                    format!("Decision {letter}{number}")
                },
            ));
        }
    }
    found.sort();
    found
}

/// Relative Markdown link targets of a line that name a decision file.
fn links(line: &str, dir: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = rest[..end].split('#').next().unwrap_or("");
        if target.is_empty()
            || target.contains("://")
            || target.starts_with(['/', '#'])
            || !is_prose(target)
        {
            continue;
        }
        let mut parts: Vec<&str> = if dir.is_empty() {
            Vec::new()
        } else {
            dir.split('/').collect()
        };
        for part in target.split('/') {
            match part {
                "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        parts.clear();
                        break;
                    }
                }
                other => parts.push(other),
            }
        }
        let path = parts.join("/");
        let decision_file = path
            .to_ascii_lowercase()
            .split(['/', '-', '_', '.'])
            .any(|word| matches!(word, "adr" | "adrs" | "decision" | "decisions" | "rfc"));
        if decision_file && safe_path(&path) && !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

pub(super) fn fence(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("```") || line.starts_with("~~~")
}

pub(super) fn secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    SECRET_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// A backticked code name: snake case, camel case or a `::` path, with nothing credential-like.
fn identifier(token: &str) -> bool {
    let last = token.rsplit("::").next().unwrap_or(token);
    let bytes = last.as_bytes();
    (3..=64).contains(&token.len())
        && !secret(token)
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
        && token.split("::").all(|part| {
            part.bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && !part.contains(':')
        })
        && bytes.len() >= 3
        && token.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !(token.len() >= 16 && token.bytes().all(|b| b.is_ascii_hexdigit()))
        && (token.contains("::")
            || last.contains('_')
            || (bytes.iter().skip(1).any(u8::is_ascii_uppercase)
                && bytes.iter().any(u8::is_ascii_lowercase)))
}

fn backticked(line: &str) -> Vec<String> {
    line.split('`')
        .skip(1)
        .step_by(2)
        .filter(|token| identifier(token))
        .map(str::to_owned)
        .collect()
}

fn lookup_name(ident: &str) -> &str {
    ident.rsplit("::").next().unwrap_or(ident)
}

fn exception(line: &str) -> bool {
    ["exception", "exceptions", "except"]
        .iter()
        .any(|word| has_term(line, word))
}

fn invariant(line: &str) -> bool {
    INVARIANT_WORDS.iter().any(|word| has_term(line, word))
        || ((has_term(line, "do") || has_term(line, "does")) && has_term(line, "not"))
}

/// The first decision identifier after "superseded by" on a marker line.
fn superseded_by(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let at = lower.find("superseded by")? + "superseded by".len();
    cites(&line[at..]).into_iter().next().map(|(_, id)| id)
}

/// One document, parsed once.
struct Parsed {
    lines: Vec<String>,
    fenced: Vec<bool>,
    headings: Vec<(u32, usize)>,
    /// Lines that name a decision: a heading's identifiers, or the identifier a line starts with.
    anchors: Vec<(u32, Option<usize>, Vec<String>)>,
    markers: Vec<(u32, Status)>,
    open: Vec<(u32, u32)>,
}

impl Parsed {
    fn new(text: &str) -> Self {
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let mut fenced = vec![false; lines.len()];
        let (mut headings, mut anchors) = (Vec::new(), Vec::new());
        let mut inside = false;
        for (index, raw) in lines.iter().enumerate() {
            let number = index as u32 + 1;
            if fence(raw) {
                inside = !inside;
                fenced[index] = true;
                continue;
            }
            if inside {
                fenced[index] = true;
                continue;
            }
            let line = raw.trim();
            if let Some((level, title)) = heading(line) {
                headings.push((number, level));
                let ids: Vec<String> = cites(title).into_iter().map(|(_, id)| id).collect();
                if !ids.is_empty() {
                    anchors.push((number, Some(level), ids));
                }
            } else if !line.starts_with('|') {
                let body = block_text(line).trim_start_matches(['*', '_']);
                if let Some((0, id)) = cites(body).into_iter().next() {
                    anchors.push((number, None, vec![id]));
                }
            }
        }
        let (markers, open) = statuses(text);
        Self {
            lines,
            fenced,
            headings,
            anchors,
            markers,
            open,
        }
    }

    fn end_of(&self, line: u32, level: Option<usize>) -> u32 {
        let next_heading = self
            .headings
            .iter()
            .find(|(at, deeper)| *at > line && level.is_none_or(|own| *deeper <= own))
            .map(|(at, _)| at - 1);
        let next_anchor = level
            .is_none()
            .then(|| {
                self.anchors
                    .iter()
                    .find(|(at, ..)| *at > line)
                    .map(|(at, ..)| at - 1)
            })
            .flatten();
        [next_heading, next_anchor]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(self.lines.len() as u32)
    }
}

struct Row {
    label: String,
    path: String,
    line: u32,
    status: Option<(u32, Status)>,
    superseded_by: Option<String>,
    open: Option<u32>,
    exceptions: Vec<(u32, bool)>,
    invariants: Vec<(u32, String)>,
}

impl Row {
    fn governing(&self) -> bool {
        self.open.is_none() && self.status.is_some_and(|(_, status)| status.accepted())
    }
}

fn row_of(parsed: &Parsed, path: &str, label: String, line: u32, level: Option<usize>) -> Row {
    let end = parsed.end_of(line, level);
    let within: Vec<(u32, Status)> = parsed
        .markers
        .iter()
        .copied()
        .filter(|(at, _)| (line..=end).contains(at))
        .collect();
    let status = nearest(&within, line);
    let superseded_by = match status {
        Some((at, Status::Superseded)) => superseded_by(&parsed.lines[at as usize - 1]),
        _ => None,
    };
    let mut row = Row {
        label,
        path: path.to_owned(),
        line,
        status,
        superseded_by,
        open: parsed
            .open
            .iter()
            .find(|(start, stop)| (*start..=*stop).contains(&line))
            .map(|(start, _)| *start),
        exceptions: Vec::new(),
        invariants: Vec::new(),
    };
    for number in line + 1..=end {
        let index = number as usize - 1;
        let text = &parsed.lines[index];
        if parsed.fenced[index] || status.is_some_and(|(at, _)| at == number) {
            continue;
        }
        if exception(text) {
            if row.exceptions.len() < MAX_EXCEPTIONS {
                let lower = text.to_ascii_lowercase();
                row.exceptions.push((
                    number,
                    lower.contains("proposed") || lower.contains("requested"),
                ));
            }
        } else if invariant(text) {
            for name in backticked(text) {
                if row.invariants.len() < MAX_INVARIANTS
                    && !row.invariants.iter().any(|(_, known)| *known == name)
                {
                    row.invariants.push((number, name));
                }
            }
        }
    }
    row
}

#[derive(Clone)]
struct Cited {
    doc: String,
    ids: Vec<String>,
    links: Vec<String>,
    /// Citations beyond the decision bound, which are not examined.
    more: usize,
}

/// The decision identifiers and decision-file links of the document that was read.
fn cited(root: &Path, returned: &[Observation], cancel: &AtomicBool) -> Option<Cited> {
    let mut tree = Tree::new(root, cancel)?;
    let doc = returned
        .iter()
        .find(|o| is_prose(&o.path) && safe_path(&o.path))?
        .path
        .clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc).cloned().collect();
    let text = tree.read(&doc, MAX_DOC_BYTES)?;
    generated::observed_lines(&text, &observed)?;
    let dir = doc.rsplit_once('/').map_or("", |(dir, _)| dir);
    let (mut ids, mut linked) = (Vec::<String>::new(), Vec::<String>::new());
    let mut inside = false;
    for line in text.lines() {
        if fence(line) {
            inside = !inside;
            continue;
        }
        if inside {
            continue;
        }
        for (_, id) in cites(line) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        for path in links(line, dir) {
            if !linked.contains(&path) {
                linked.push(path);
            }
        }
    }
    let total = ids.len() + linked.len();
    ids.truncate(MAX_DECISIONS);
    linked.truncate(MAX_DECISIONS - ids.len());
    let more = total - (ids.len() + linked.len());
    (total > 0 && !tree.over).then_some(Cited {
        doc,
        ids,
        links: linked,
        more,
    })
}

struct Def {
    ident: String,
    path: String,
    line: u32,
}

struct Resolved {
    worktree: PathBuf,
    text: String,
    /// Invariant identifiers still to look up, at most `MAX_LOOKUPS`.
    identifiers: Vec<String>,
}

struct Request<'a> {
    root: &'a Path,
    wiki: bool,
    prefix: bool,
    returned: &'a [Observation],
    cited: &'a Cited,
    candidates: &'a [(String, Vec<String>)],
    defs: &'a [Def],
}

fn load<'m>(
    tree: &mut Tree<'_>,
    docs: &'m mut BTreeMap<String, Option<Parsed>>,
    path: &str,
) -> Option<&'m Parsed> {
    if !docs.contains_key(path) {
        let parsed = if safe_path(path) && is_prose(path) {
            tree.read(path, MAX_DOC_BYTES)
                .map(|text| Parsed::new(&text))
        } else {
            None
        };
        docs.insert(path.to_owned(), parsed);
    }
    docs.get(path)?.as_ref()
}

fn resolve(request: &Request<'_>, cancel: &AtomicBool) -> Option<Resolved> {
    let mut tree = Tree::new(request.root, cancel)?;
    let cited = request.cited;
    let doc_path = &cited.doc;
    let observed: Vec<Observation> = request
        .returned
        .iter()
        .filter(|o| o.path == *doc_path)
        .cloned()
        .collect();
    let text = tree.read(doc_path, MAX_DOC_BYTES)?;
    generated::observed_lines(&text, &observed)?;
    let mut docs = BTreeMap::from([(doc_path.clone(), Some(Parsed::new(&text)))]);
    let mut rows: Vec<Row> = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();
    for id in &cited.ids {
        let mut paths: Vec<String> = request
            .candidates
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, paths)| paths.clone())
            .unwrap_or_default();
        paths.truncate(MAX_CANDIDATES);
        paths.push(doc_path.clone());
        let mut best: Option<Row> = None;
        'search: for path in paths
            .iter()
            .enumerate()
            .filter(|(n, p)| !paths[..*n].contains(p))
            .map(|(_, p)| p)
        {
            let Some(parsed) = load(&mut tree, &mut docs, path) else {
                continue;
            };
            for (line, level, named) in &parsed.anchors {
                if !named.contains(id) {
                    continue;
                }
                let row = row_of(parsed, path, id.clone(), *line, *level);
                let marked = row.status.is_some();
                if marked || best.is_none() {
                    best = Some(row);
                }
                if marked {
                    break 'search;
                }
            }
        }
        match best {
            Some(row) => rows.push(row),
            None => unresolved.push(id.clone()),
        }
    }
    for path in &cited.links {
        let Some(parsed) = load(&mut tree, &mut docs, path) else {
            unresolved.push(path.clone());
            continue;
        };
        let line = parsed.headings.first().map_or(1, |(at, _)| *at);
        rows.push(row_of(parsed, path, path.clone(), line, None));
    }
    if rows.is_empty() || rows.iter().all(|row| row.status.is_none()) || tree.over {
        return None;
    }
    let mut identifiers: Vec<String> = Vec::new();
    for name in rows
        .iter()
        .filter(|row| row.governing())
        .flat_map(|row| row.invariants.iter().map(|(_, name)| name))
    {
        if !identifiers.contains(name) && identifiers.len() < MAX_LOOKUPS {
            identifiers.push(name.clone());
        }
    }
    let mut sites: Vec<(String, String, u32)> = Vec::new();
    for def in request.defs {
        let Some(text) = tree.read(&def.path, MAX_DOC_BYTES) else {
            continue;
        };
        let name = lookup_name(&def.ident).to_ascii_lowercase();
        let first = (def.line as usize).saturating_sub(1);
        let near = text.lines().skip(first).take(2);
        if def.line > 0 && near.into_iter().any(|line| has_term(line, &name)) {
            sites.push((def.ident.clone(), def.path.clone(), def.line));
        }
    }
    let mut files: Vec<&str> = docs
        .iter()
        .filter(|(_, parsed)| parsed.is_some())
        .map(|(path, _)| path.as_str())
        .collect();
    files.extend(sites.iter().map(|(_, path, _)| path.as_str()));
    if !tree.current(&files) {
        return None;
    }
    let worktree = std::fs::canonicalize(request.root).ok()?;
    let (wiki, prefix) = (request.wiki, request.prefix);
    let p = |path: &str, line: u32| {
        if wiki {
            format!("[[{path}]]:{line}")
        } else {
            format!("`{path}:{line}`")
        }
    };
    let label = match (prefix, head_commit(&worktree)) {
        (true, Some(commit)) => format!(" (AIRK, working copy at commit {commit})"),
        (true, None) => " (AIRK, read from the working folder)".to_owned(),
        (false, Some(commit)) => format!(" (commit {commit})"),
        (false, None) => String::new(),
    };
    let mut text = format!(
        "Decisions cited by the proposal{label}: {} resolved.",
        rows.len()
    );
    for row in &rows {
        text.push_str(&format!("\n- {} {}: ", row.label, p(&row.path, row.line)));
        match row.status {
            Some((at, Status::Superseded)) => {
                let by = row
                    .superseded_by
                    .as_ref()
                    .map(|id| format!(" by {id}"))
                    .unwrap_or_default();
                text.push_str(&format!(
                    "superseded{by} (marker {}), so it cannot block",
                    p(&row.path, at)
                ));
            }
            Some((at, status)) => {
                text.push_str(&format!("{} (marker {})", status.word(), p(&row.path, at)))
            }
            None => text.push_str("no status marker"),
        }
        if let Some(at) = row.open {
            text.push_str(&format!("; inside open questions ({})", p(&row.path, at)));
        }
        if row.governing() {
            for (at, proposed) in &row.exceptions {
                let kind = if *proposed { "proposed" } else { "accepted" };
                text.push_str(&format!("\n  {kind} exception at {}", p(&row.path, *at)));
            }
            for (at, name) in &row.invariants {
                if !identifiers.contains(name) {
                    continue;
                }
                match sites.iter().find(|(known, ..)| known == name) {
                    Some((_, path, line)) => text.push_str(&format!(
                        "\n  invariant {} names `{name}`; implementation {}",
                        p(&row.path, *at),
                        p(path, *line)
                    )),
                    None => text.push_str(&format!(
                        "\n  invariant {} names `{name}`; no implementation found",
                        p(&row.path, *at)
                    )),
                }
            }
        }
    }
    if !unresolved.is_empty() {
        text.push_str(&format!("\nNot resolved: {}.", unresolved.join(", ")));
    }
    if cited.more > 0 {
        text.push_str(&format!(
            "\n{} further citations not examined (limit {MAX_DECISIONS}).",
            cited.more
        ));
    }
    Some(Resolved {
        worktree,
        text,
        identifiers,
    })
}

/// Markdown files returned for one search, at most `MAX_CANDIDATES`.
pub(super) fn indexed_markdown(reply: &Value) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for path in reply
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("path")?.as_str())
    {
        if is_prose(path) && safe_path(path) && !found.iter().any(|known| known == path) {
            found.push(path.to_owned());
        }
    }
    found.truncate(MAX_CANDIDATES);
    found
}

/// The first non-test definition of a name in a definition search reply.
fn indexed_definition(reply: &Value) -> Option<(String, u32)> {
    reply.get("results")?.as_array()?.iter().find_map(|item| {
        let path = item.get("path")?.as_str()?;
        let line = u32::try_from(item.get("line")?.as_u64()?).ok()?;
        (item.get("kind")?.as_str()? == "definition"
            && item.get("role").and_then(Value::as_str) != Some("test")
            && !is_prose(path)
            && safe_path(path))
        .then(|| (path.to_owned(), line))
    })
}

/// Whether this event may start a proposal review: the switch, an open request and a prose read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_proposal_decisions
        && requested
        && returned
            .iter()
            .any(|o| is_prose(&o.path) && safe_path(&o.path))
}

/// One bounded index search. `None` means the window closed or the read failed.
pub(super) async fn find(
    cx: &Context<'_>,
    index: &str,
    query: &str,
    kind: &str,
    limit: usize,
    deadline: Instant,
) -> Option<Option<Value>> {
    if Instant::now() >= deadline {
        return None;
    }
    let mut arguments = Map::new();
    arguments.insert("query".into(), json!(query));
    arguments.insert("kind".into(), json!(kind));
    arguments.insert("limit".into(), json!(limit));
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(false));
    let remaining = deadline.saturating_duration_since(Instant::now());
    let response = read_within(cx, index, "airk_find_code", arguments, remaining).await?;
    Some(tool_reply(&response, FIND_SCHEMA))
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
        let requested = hooks.sessions.proposal_check(cx.key, root);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, requested, returned)
        {
            return None;
        }
    }
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let late = || Some(Ok(HookReply::nothing(HookReason::Late)));
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    if Instant::now() >= deadline {
        return late();
    }
    let session = format!("{:?}", cx.key);
    let (root_path, observed) = (Path::new(root).to_owned(), returned.to_vec());
    let cited = match generated::run(&gate, session.clone(), deadline, {
        let (root_path, observed) = (root_path.clone(), observed.clone());
        move |cancel| cited(&root_path, &observed, cancel)
    })
    .await
    {
        generated::Run::Done(Some(cited)) => cited,
        generated::Run::Late => return late(),
        _ => return nothing(),
    };
    let mut candidates = Vec::new();
    for id in &cited.ids {
        let Some(reply) = find(cx, index, id, "text", SEARCH_LIMIT, deadline).await else {
            return late();
        };
        candidates.push((
            id.clone(),
            reply
                .map(|reply| indexed_markdown(&reply))
                .unwrap_or_default(),
        ));
    }
    let wording = (cx.wording.wiki, cx.wording.prefix);
    let pass = |defs: Vec<Def>| {
        let (root_path, observed, cited) = (root_path.clone(), observed.clone(), cited.clone());
        let candidates = candidates.clone();
        let gate = gate.clone();
        let session = session.clone();
        async move {
            generated::run(&gate, session, deadline, move |cancel| {
                resolve(
                    &Request {
                        root: &root_path,
                        wiki: wording.0,
                        prefix: wording.1,
                        returned: &observed,
                        cited: &cited,
                        candidates: &candidates,
                        defs: &defs,
                    },
                    cancel,
                )
            })
            .await
        }
    };
    let first = match pass(Vec::new()).await {
        generated::Run::Done(Some(first)) => first,
        generated::Run::Late => return late(),
        _ => return nothing(),
    };
    let mut defs = Vec::new();
    for ident in &first.identifiers {
        let Some(reply) = find(cx, index, lookup_name(ident), "definition", 4, deadline).await
        else {
            return late();
        };
        if let Some((path, line)) = reply.as_ref().and_then(indexed_definition) {
            defs.push(Def {
                ident: ident.clone(),
                path,
                line,
            });
        }
    }
    let prepared = if defs.is_empty() {
        first
    } else {
        match pass(defs).await {
            generated::Run::Done(Some(done)) => done,
            generated::Run::Late => return late(),
            _ => return nothing(),
        }
    };
    let digest = framed_digest(
        b"proposal-decisions/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    let fact = format!("proposals:{digest}");
    Some(Ok(admit_legacy_after_read(
        cx,
        &fact,
        prepared.text,
        deadline,
        |sessions| sessions.proposal_check(cx.key, root),
    )))
}

#[cfg(test)]
mod tests;

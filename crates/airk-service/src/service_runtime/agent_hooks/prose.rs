// SPDX-License-Identifier: Apache-2.0
//! N17, decision A31: what a rewrite of a prose span must not lose.
//!
//! After an explicit `edit_prose` request and a completed read of a Markdown document, the lines
//! the read returned are the span about to be edited. Four kinds of item are found inside it,
//! mechanically and outside code fences: defined terms (a backticked name with a definition site of
//! the shared N19 reader, or a table row that lists it as a value, in the same document or in at
//! most four index-returned Markdown documents), exception clauses (a closed list of cue phrases),
//! placeholders (a closed set of token shapes) and capitalized normative keywords.
//!
//! Output names the kind, `path:line` and the term, token or cue itself, then asks that these are
//! kept. It never quotes clause text. A span without any item, a span that is not a verified,
//! bounded range, or any unreadable, stale or over-bound file delivers nothing.

use super::claims::{MAX_DOC_BYTES, Tree, head_commit, is_prose, safe_path};
use super::definitions::{has_term, sites};
use super::proposals::{fence, find, indexed_markdown, secret};
use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings};
use airk_core::identity::framed_digest;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tokio::time::Instant;

const MAX_SPAN_LINES: usize = 400;
const MAX_ITEMS: usize = 12;
const MAX_TERMS: usize = 24;
const MAX_SEARCHES: usize = 4;
const MAX_DOCS: usize = 4;
const SEARCH_LIMIT: usize = 16;
const EXCEPTION_CUES: [&str; 16] = [
    "except",
    "unless",
    "does not apply",
    "do not apply",
    "other than",
    "with the exception of",
    "provided that",
    "regardless of",
    "irrespective of",
    "no matter",
    "even if",
    "even when",
    "only if",
    "only when",
    "only after",
    "whatever",
];
const HTML_TAGS: [&str; 14] = [
    "br", "p", "a", "b", "i", "em", "strong", "code", "pre", "ul", "ol", "li", "div", "span",
];
const NORMATIVE: [&str; 4] = ["MUST", "SHALL", "SHOULD", "MAY"];
const FLAGS: [&str; 6] = ["[TODO]", "[TBD]", "[FIXME]", "[XXX]", "TBD", "TBA"];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Exception,
    Placeholder,
    Normative,
    Term,
}

struct Item {
    line: u32,
    kind: Kind,
    token: String,
    /// For a term, where it is defined.
    site: Option<(String, u32)>,
}

struct Scanned {
    worktree: PathBuf,
    path: String,
    span: (u32, u32),
    items: Vec<Item>,
    /// Terms of the span without a definition site yet, in order.
    unresolved: Vec<String>,
}

/// The parts of a line outside inline code.
fn outside_code(line: &str) -> String {
    line.split('`').step_by(2).collect::<Vec<_>>().join(" ")
}

fn inside_code(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

fn token_chars(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && !secret(name)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Names between `open` and `close`, such as `{{name}}`.
fn delimited(line: &str, open: &str, close: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find(open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(close) else {
            break;
        };
        let name = after[..end].trim();
        if token_chars(name) {
            found.push(format!("{open}{name}{close}"));
        }
        rest = &after[end + close.len()..];
    }
    found
}

/// Angle placeholders: `<NAME>` in capitals anywhere, and a lowercase `<name>` only inside code
/// and not as a generic argument or an HTML tag.
fn angled(segment: &str, code: bool) -> Vec<String> {
    let bytes = segment.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = segment[at..].find('<') {
        let start = at + open;
        at = start + 1;
        let Some(len) = segment[start + 1..].find('>') else {
            break;
        };
        let name = &segment[start + 1..start + 1 + len];
        let upper = name.len() >= 2
            && name.len() <= 32
            && name.as_bytes()[0].is_ascii_uppercase()
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        let lower = code
            && (1..=24).contains(&name.len())
            && name.as_bytes()[0].is_ascii_lowercase()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            && !HTML_TAGS.contains(&name)
            && (start == 0 || !bytes[start - 1].is_ascii_alphanumeric());
        if (upper || lower) && !secret(name) {
            found.push(format!("<{name}>"));
        }
    }
    found
}

fn placeholders(line: &str) -> Vec<String> {
    let mut found = delimited(line, "{{", "}}");
    found.extend(delimited(line, "${", "}"));
    found.extend(angled(&outside_code(line), false));
    for code in inside_code(line) {
        found.extend(angled(code, true));
    }
    let plain = outside_code(line);
    for flag in FLAGS {
        let mut from = 0;
        while let Some(at) = plain[from..].find(flag) {
            let (start, end) = (from + at, from + at + flag.len());
            let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            let edge = flag.starts_with('[')
                || ((start == 0 || !word(plain.as_bytes()[start - 1]))
                    && (end == plain.len() || !word(plain.as_bytes()[end])));
            if edge && !found.iter().any(|known| known == flag) {
                found.push(flag.to_owned());
            }
            from = end;
        }
    }
    found.dedup();
    found
}

/// Capitalized requirement keywords outside code, with `NOT` attached when it follows.
fn normative(line: &str) -> Vec<String> {
    let plain = outside_code(line);
    let words: Vec<&str> = plain
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .collect();
    let mut found: Vec<String> = Vec::new();
    for (n, word) in words.iter().enumerate() {
        if !NORMATIVE.contains(word) {
            continue;
        }
        let token = if words.get(n + 1) == Some(&"NOT") && *word != "MAY" {
            format!("{word} NOT")
        } else {
            (*word).to_owned()
        };
        if !found.contains(&token) {
            found.push(token);
        }
    }
    found
}

fn cue(line: &str) -> Option<&'static str> {
    let plain = outside_code(line);
    EXCEPTION_CUES
        .iter()
        .copied()
        .find(|cue| has_term(&plain, cue))
}

/// A backticked name that can be a defined term and cannot carry a credential.
fn term_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    (3..=40).contains(&token.len())
        && token.as_bytes()[0].is_ascii_alphabetic()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && !token.ends_with(['.', '-'])
        && token.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !(token.len() >= 16 && token.bytes().all(|b| b.is_ascii_hexdigit()))
        && !secret(token)
        && !matches!(lower.as_str(), "true" | "false" | "null" | "none")
}

fn separator(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('|')
        && line.contains('-')
        && line.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '))
}

/// Table rows that list `term` (lowercase) as a value cell with a description after it. The
/// header row of a table and the first cell, which the shared reader covers, are not counted.
fn value_sites(text: &str, term: &str) -> Vec<u32> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    let mut fenced = false;
    for (index, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if fence(line) {
            fenced = !fenced;
            continue;
        }
        if fenced || !line.starts_with('|') || lines.get(index + 1).is_some_and(|n| separator(n)) {
            continue;
        }
        let inner = line.replace("\\|", "\u{1}");
        let cells: Vec<&str> = inner.trim_matches('|').split('|').collect();
        let hit = cells.iter().enumerate().skip(1).any(|(at, cell)| {
            at + 1 < cells.len()
                && cell.trim().trim_matches('`').eq_ignore_ascii_case(term)
                && !cells[at + 1..].iter().all(|rest| rest.trim().is_empty())
        });
        if hit {
            found.push(index as u32 + 1);
        }
    }
    found
}

/// The first definition-site line of a term in one document.
fn site_of(text: &str, term: &str) -> Option<u32> {
    let lower = term.to_ascii_lowercase();
    let mut lines = sites(text, &lower);
    lines.extend(value_sites(text, &lower));
    lines.into_iter().min()
}

fn resolve(
    root: &Path,
    doc: &str,
    observed: &[Observation],
    candidates: &[String],
    cancel: &AtomicBool,
) -> Option<Scanned> {
    let mut tree = Tree::new(root, cancel)?;
    let text = tree.read(doc, MAX_DOC_BYTES)?;
    let spanned: Vec<Observation> = observed.iter().filter(|o| o.path == doc).cloned().collect();
    let numbers = generated::observed_lines(&text, &spanned)?;
    if numbers.len() > MAX_SPAN_LINES {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut inside = false;
    let mut fenced = vec![false; lines.len()];
    for (index, raw) in lines.iter().enumerate() {
        if fence(raw) {
            inside = !inside;
            fenced[index] = true;
        } else {
            fenced[index] = inside;
        }
    }
    let usable = |number: u32| {
        let index = (number as usize).checked_sub(1)?;
        (!fenced.get(index).copied()?).then(|| lines[index])
    };
    let mut items: Vec<Item> = Vec::new();
    let mut terms: Vec<(String, u32)> = Vec::new();
    for number in &numbers {
        let Some(line) = usable(*number) else {
            continue;
        };
        let item = |kind, token: String| Item {
            line: *number,
            kind,
            token,
            site: None,
        };
        let joined = match usable(number + 1).filter(|_| numbers.contains(&(number + 1))) {
            Some(next) => format!("{line} {next}"),
            None => line.to_owned(),
        };
        let next_alone = usable(number + 1).and_then(cue);
        let own = cue(line);
        let across = cue(&joined).filter(|_| next_alone.is_none());
        if let Some(found) = own.or(across) {
            items.push(item(Kind::Exception, found.to_owned()));
        }
        for token in placeholders(line) {
            items.push(item(Kind::Placeholder, token));
        }
        for token in normative(line) {
            items.push(item(Kind::Normative, token));
        }
        for token in inside_code(line) {
            if term_token(token)
                && !terms.iter().any(|(known, _)| known == token)
                && terms.len() < MAX_TERMS
            {
                terms.push((token.to_owned(), *number));
            }
        }
    }
    let mut docs: BTreeMap<&str, Option<String>> = BTreeMap::new();
    let mut unresolved = Vec::new();
    for (term, number) in &terms {
        let mut site = site_of(&text, term).map(|line| (doc.to_owned(), line));
        if site.is_none() {
            for path in candidates.iter().filter(|p| p.as_str() != doc) {
                if !docs.contains_key(path.as_str()) {
                    let loaded = (safe_path(path) && is_prose(path))
                        .then(|| tree.read(path, MAX_DOC_BYTES))
                        .flatten();
                    docs.insert(path.as_str(), loaded);
                }
                if let Some(Some(other)) = docs.get(path.as_str())
                    && let Some(line) = site_of(other, term)
                {
                    site = Some((path.clone(), line));
                    break;
                }
            }
        }
        match site {
            Some(site) => items.push(Item {
                line: *number,
                kind: Kind::Term,
                token: term.clone(),
                site: Some(site),
            }),
            None => unresolved.push(term.clone()),
        }
    }
    let mut files: Vec<&str> = vec![doc];
    files.extend(
        docs.iter()
            .filter(|(_, loaded)| loaded.is_some())
            .map(|(path, _)| *path),
    );
    if tree.over || !tree.current(&files) {
        return None;
    }
    items.sort_by(|a, b| (a.line, a.kind, &a.token).cmp(&(b.line, b.kind, &b.token)));
    let first = *numbers.first()?;
    let last = *numbers.last()?;
    Some(Scanned {
        worktree: std::fs::canonicalize(root).ok()?,
        path: doc.to_owned(),
        span: (first, last),
        items,
        unresolved,
    })
}

fn render(found: &Scanned, wiki: bool, prefix: bool) -> Option<String> {
    if found.items.is_empty() {
        return None;
    }
    let p = |path: &str, line: u32| {
        if wiki {
            format!("[[{path}]]:{line}")
        } else {
            format!("`{path}:{line}`")
        }
    };
    let label = match (prefix, head_commit(&found.worktree)) {
        (true, Some(commit)) => format!(" (AIRK, working copy at commit {commit})"),
        (true, None) => " (AIRK, read from the working folder)".to_owned(),
        (false, Some(commit)) => format!(" (commit {commit})"),
        (false, None) => String::new(),
    };
    let (first, last) = found.span;
    let range = if wiki {
        format!("[[{}]]:{first}-{last}", found.path)
    } else {
        format!("`{}:{first}-{last}`", found.path)
    };
    let mut text = format!("Meaning inside the span {range}{label}:");
    for item in found.items.iter().take(MAX_ITEMS) {
        let at = p(&found.path, item.line);
        let line = match item.kind {
            Kind::Exception => format!("exception clause (cue `{}`) at {at}", item.token),
            Kind::Placeholder => format!("placeholder `{}` at {at}", item.token),
            Kind::Normative => format!("normative keyword `{}` at {at}", item.token),
            Kind::Term => match &item.site {
                Some((path, line)) => format!(
                    "defined term `{}` at {at}; defined at {}",
                    item.token,
                    p(path, *line)
                ),
                None => continue,
            },
        };
        text.push_str(&format!("\n- {line}"));
    }
    let more = found.items.len().saturating_sub(MAX_ITEMS);
    if more > 0 {
        text.push_str(&format!(
            "\n{more} further items not listed (limit {MAX_ITEMS})."
        ));
    }
    text.push_str("\nKeep these when rewriting the span.");
    Some(text)
}

/// Whether this event may start a prose check: the switch, an open request and a prose read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_prose_invariants && requested && span_of(returned).is_some()
}

/// The first returned Markdown range: the file the agent is about to edit.
fn span_of(returned: &[Observation]) -> Option<&str> {
    returned
        .iter()
        .find(|o| {
            is_prose(&o.path)
                && safe_path(&o.path)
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
    {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let requested = hooks.sessions.prose_check(cx.key, root);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, requested, returned)
        {
            return None;
        }
    }
    let doc = span_of(returned)?.to_owned();
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let late = || Some(Ok(HookReply::nothing(HookReason::Late)));
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    if Instant::now() >= deadline {
        return late();
    }
    let session = format!("{:?}", cx.key);
    let (root_path, observed) = (Path::new(root).to_owned(), returned.to_vec());
    let pass = |candidates: Vec<String>| {
        let (root_path, observed, doc) = (root_path.clone(), observed.clone(), doc.clone());
        let (gate, session) = (gate.clone(), session.clone());
        async move {
            generated::run(&gate, session, deadline, move |cancel| {
                resolve(&root_path, &doc, &observed, &candidates, cancel)
            })
            .await
        }
    };
    let first = match pass(Vec::new()).await {
        generated::Run::Done(Some(first)) => first,
        generated::Run::Late => return late(),
        _ => return nothing(),
    };
    let mut candidates: Vec<String> = Vec::new();
    for term in first.unresolved.iter().take(MAX_SEARCHES) {
        let Some(reply) = find(cx, index, term, "text", SEARCH_LIMIT, deadline).await else {
            return late();
        };
        for path in reply.map(|r| indexed_markdown(&r)).unwrap_or_default() {
            if path != doc && !candidates.contains(&path) {
                candidates.push(path);
            }
        }
    }
    candidates.truncate(MAX_DOCS);
    let prepared = if candidates.is_empty() {
        first
    } else {
        match pass(candidates).await {
            generated::Run::Done(Some(done)) => done,
            generated::Run::Late => return late(),
            _ => return nothing(),
        }
    };
    let Some(text) = render(&prepared, cx.wording.wiki, cx.wording.prefix) else {
        return nothing();
    };
    let digest = framed_digest(
        b"prose-invariants/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            text.as_bytes(),
        ],
    );
    let fact = format!("prose:{digest}");
    Some(Ok(admit_legacy_after_read(
        cx,
        &fact,
        text,
        deadline,
        |sessions| sessions.prose_check(cx.key, root),
    )))
}

#[cfg(test)]
mod tests;

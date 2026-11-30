// SPDX-License-Identifier: Apache-2.0
//! N4, decision A67: what a rollout guide says about two versions before a compatibility finding.
//!
//! After an explicit rollout or compatibility review that names exactly two product versions and
//! a completed read of a Markdown guide, the returned lines are scanned for closed kinds of
//! statement, each cited by line:
//!
//! - **order**: "in any order", "in whatever order", "no flag day" or "nothing has to move in
//!   lockstep" say no rollout order is required; "upgrade the hosts first", "must be upgraded
//!   first", "before upgrading the clients" or a flag day say one is. Both kinds, a negated
//!   order line, or an order line naming a version other than the requested ones refuse.
//! - **pairing table**: a verified Markdown table (returned, contiguous header, separator and
//!   rows of one width) whose header and first-column cells pair a host, server, client, reader,
//!   writer, producer or consumer role with each requested version.
//! - **unclassified references**: unnegated lines naming both requested versions with rollback
//!   or replacement wording, or with failure wording. They are references, not findings.
//!
//! Only visible prose is evidence: front matter, fenced code (closed only by its own character
//! and at least its length, indented at most three spaces), indented code, block quotes, inline
//! code spans and HTML comments are dropped. Unclosed or TOML front matter, markup that hides
//! text, an overlong line, or a version that shares a requested major but not its numbers (an
//! older or other release line) refuses the document. Every line, version token and table row is
//! charged to the scan budget, which also checks cancellation. The fact reports what the document
//! says, never that the code behaves that way, and it quotes no prose.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::evidence::{Evidence, ReadLimits};
use super::render::{CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token};
use super::{Context, HookReason, HookReply, Wording, admit_after_read, generated};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings};
use airk_core::identity::framed_digest;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tokio::time::Instant;

/// Cited lines per statement kind; more refuses rather than truncates.
const MAX_CITED: usize = 6;
/// A longer line refuses the document.
const MAX_LINE: usize = 16 * 1024;
const READ_LIMITS: ReadLimits = ReadLimits { files: 1, file_bytes: MAX_DOC_BYTES, total_bytes: MAX_DOC_BYTES };
const SCAN: ScanLimits = ScanLimits { matches: 256 * 1024, bytes: 3 * MAX_DOC_BYTES as usize };

const ORDER_FREE: [&str; 5] = ["in any order", "in whatever order", "no flag day", "nothing has to move in lockstep", "order does not matter"];
const ORDER_REQUIRED: [&str; 9] = [
    "upgrade the hosts first",
    "upgrade hosts first",
    "upgrade the clients first",
    "upgrade clients first",
    "upgrade the servers first",
    "upgrade servers first",
    "must be upgraded first",
    "before upgrading the clients",
    "before upgrading clients",
];
const CAVEATS: [&str; 8] = ["replace", "replacing", "downgrade", "roll back", "rollback", "back out", "revert", "rolled back"];
const FAILURES: [&str; 6] = ["fail", "fails", "break", "breaks", "reject", "rejects"];
const NEGATIONS: [&str; 19] = [
    "not", "no", "never", "nor", "without", "cannot", "can't", "cant", "don't", "doesn't", "didn't", "won't", "isn't",
    "aren't", "shouldn't", "needn't", "mustn't", "couldn't", "wouldn't",
];
const ROLES: [&str; 14] = [
    "host", "hosts", "server", "servers", "client", "clients", "reader", "readers", "writer", "writers", "producer",
    "producers", "consumer", "consumers",
];

fn words(line: &str) -> Vec<String> {
    line.to_ascii_lowercase()
        .replace(['’', '‘'], "'")
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn negated(text: &str) -> bool {
    words(text).iter().any(|w| NEGATIONS.contains(&w.as_str()))
}

/// The dotted version tokens on a line (`6.x`, `7.0`, `v6.0.1`), as their parts. One linear walk:
/// every maximal run of letters, digits and dots is read once, and each run with a dot is charged.
/// `net8.0`, `1.5x` and `1.2.3.4.5` are not versions.
fn versions(line: &str, budget: &ScanBudget<'_>) -> Option<Vec<Vec<String>>> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.') {
            i += 1;
        }
        let run = line[start..i].trim_end_matches('.');
        if !run.contains('.') {
            continue;
        }
        budget.charge_matches(1).ok()?;
        let parts: Vec<&str> = run.split('.').collect();
        let head = parts[0].strip_prefix('v').unwrap_or(parts[0]);
        let digits = |p: &str| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
        if (2..=4).contains(&parts.len()) && digits(head) && parts[1..].iter().all(|p| *p == "x" || digits(p)) {
            out.push(std::iter::once(head).chain(parts[1..].iter().copied()).map(str::to_owned).collect());
        }
    }
    Some(out)
}

/// Whether a version token names the requested version: equal parts up to the shorter, or `x`.
fn names(token: &[String], requested: &[&str]) -> bool {
    for (part, wanted) in token.iter().zip(requested) {
        if part == "x" {
            return true;
        }
        if part != wanted {
            return false;
        }
    }
    true
}

/// The requested versions a line names (by index), or `None` when it names a version that shares
/// a requested major but not its numbers.
fn named(tokens: &[Vec<String>], requested: &[Vec<&str>; 2]) -> Option<[bool; 2]> {
    let mut hit = [false; 2];
    for token in tokens {
        for (index, wanted) in requested.iter().enumerate() {
            if names(token, wanted) {
                hit[index] = true;
            } else if token[0] == wanted[0] {
                return None;
            }
        }
    }
    Some(hit)
}

/// Leading indentation in columns, a tab counting four.
fn indent(line: &str) -> usize {
    line.chars().take_while(|c| matches!(c, ' ' | '\t')).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// The fence a line opens or closes: its character and length, indented at most three columns.
fn fence_of(line: &str) -> Option<(char, usize)> {
    if indent(line) > 3 {
        return None;
    }
    let trimmed = line.trim_start();
    let first = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = trimmed.chars().take_while(|c| *c == first).count();
    (count >= 3).then_some((first, count))
}

/// Lines of a closed YAML front-matter block at the top of the file; `None` when it is unclosed
/// or in another format.
fn front_matter(text: &str) -> Option<usize> {
    let mut lines = text.lines();
    let first = lines.next().map(|l| l.trim_start_matches('\u{feff}').trim_end());
    match first {
        Some("+++") => None,
        Some("---") => lines.position(|l| matches!(l.trim_end(), "---" | "...")).map(|at| at + 2),
        _ => Some(0),
    }
}

/// Whether a line carries markup that hides it from a reader.
fn hidden(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    ["aria-hidden", " hidden>", " hidden ", " hidden=", "display:none", "display: none"].iter().any(|cue| lower.contains(cue))
}

/// Text outside inline code spans: a run of backticks closes only at a run of the same length; an
/// unmatched run is literal.
fn without_code_spans(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        out.push_str(&rest[..open]);
        let run = rest[open..].chars().take_while(|c| *c == '`').count();
        let after = &rest[open + run..];
        let mut search = after;
        let mut close = None;
        while let Some(at) = search.find('`') {
            let len = search[at..].chars().take_while(|c| *c == '`').count();
            let offset = after.len() - search.len() + at;
            if len == run {
                close = Some(offset + len);
                break;
            }
            search = &search[at + len..];
        }
        match close {
            Some(end) => {
                out.push(' ');
                rest = &after[end..];
            }
            None => {
                out.push_str(&rest[open..open + run]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Visible Markdown prose: lines outside front matter, fences, indented code and block quotes,
/// with HTML comments (which may span lines) and inline code spans removed. Every line is charged.
fn statement_lines(text: &str, budget: &ScanBudget<'_>) -> Option<Vec<(u32, String)>> {
    let skip = front_matter(text)?;
    let mut fence: Option<(char, usize)> = None;
    let mut comment = false;
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate().skip(skip) {
        budget.charge_matches(1).ok()?;
        budget.charge_bytes(line.len()).ok()?;
        if line.len() > MAX_LINE || hidden(line) {
            return None;
        }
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
            if indent(line) > 3 || line.trim_start().starts_with('>') {
                continue;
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
        out.push((index as u32 + 1, without_code_spans(&visible)));
    }
    Some(out)
}

/// The cells of a pipe table row; escaped pipes are not supported.
fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    (!inner.contains("\\|")).then(|| inner.split('|').map(str::trim).collect())
}

fn separator(cell: &str) -> bool {
    let dashes = cell.trim_start_matches(':').trim_end_matches(':');
    dashes.len() >= 3 && dashes.bytes().all(|b| b == b'-')
}

/// A role cell: it names a host, server, client, reader, writer, producer or consumer, and its
/// versions name exactly one requested version.
fn role_cell(cell: &str, requested: &[Vec<&str>; 2], budget: &ScanBudget<'_>) -> Option<Option<usize>> {
    let tokens = versions(cell, budget)?;
    let Some(hit) = named(&tokens, requested) else {
        return Some(None);
    };
    let role = words(cell).iter().any(|w| ROLES.contains(&w.as_str()));
    Some(match hit {
        [true, false] if role && tokens.len() == 1 => Some(0),
        [false, true] if role && tokens.len() == 1 => Some(1),
        _ => None,
    })
}

/// A verified pairing table starting at `index`: header, separator and at least two rows, all
/// returned and contiguous in the file, of one width, whose header and first-column role cells
/// cover both requested versions. Returns the last line index, rows and version columns.
fn table_at(
    lines: &[(u32, String)],
    index: usize,
    seen: &BTreeSet<u32>,
    requested: &[Vec<&str>; 2],
    budget: &ScanBudget<'_>,
) -> Option<Option<(usize, usize, usize)>> {
    let (number, header) = &lines[index];
    let Some(head) = cells(header) else { return Some(None) };
    let contiguous = |at: usize| {
        lines.get(at).is_some_and(|(n, _)| *n == number + (at - index) as u32 && seen.contains(n))
    };
    let separated = contiguous(index + 1)
        && cells(&lines[index + 1].1).is_some_and(|sep| sep.len() == head.len() && sep.iter().all(|c| separator(c)));
    if !separated || head.len() < 3 {
        return Some(None);
    }
    let mut columns = [false; 2];
    let mut versioned = 0;
    for cell in &head[1..] {
        if let Some(at) = role_cell(cell, requested, budget)? {
            columns[at] = true;
            versioned += 1;
        }
    }
    let mut rows = [false; 2];
    let mut count = 0;
    let mut at = index + 2;
    while contiguous(at) {
        budget.charge_matches(1).ok()?;
        let Some(row) = cells(&lines[at].1) else { break };
        if row.len() != head.len() {
            return Some(None);
        }
        if let Some(which) = role_cell(row[0], requested, budget)? {
            rows[which] = true;
        }
        count += 1;
        at += 1;
    }
    Some((columns == [true, true] && rows == [true, true] && count >= 2).then_some((at - 1, count, versioned)))
}

#[derive(Default)]
struct Found {
    order_free: Vec<u32>,
    order_required: Vec<u32>,
    table: Option<(u32, u32, usize, usize)>,
    caveats: Vec<u32>,
    failures: Vec<u32>,
}

/// One pass over the returned statement lines; `None` refuses the document.
fn scan(lines: &[(u32, String)], seen: &BTreeSet<u32>, requested: &[Vec<&str>; 2], budget: &ScanBudget<'_>) -> Option<(Found, bool)> {
    let mut found = Found::default();
    let mut both_named = false;
    let mut index = 0;
    while index < lines.len() {
        budget.charge_matches(1).ok()?;
        let (number, line) = &lines[index];
        if !seen.contains(number) {
            index += 1;
            continue;
        }
        budget.charge_bytes(line.len()).ok()?;
        let tokens = versions(line, budget)?;
        let hit = named(&tokens, requested)?;
        let names_both = hit == [true, true];
        both_named |= names_both;
        if line.trim_start().starts_with('|') {
            if found.table.is_none()
                && let Some((last, rows, columns)) = table_at(lines, index, seen, requested, budget)?
            {
                found.table = Some((*number, lines[last].0, rows, columns));
                index = last + 1;
                continue;
            }
            index += 1;
            continue;
        }
        let lower = line.to_ascii_lowercase().replace(['’', '‘'], "'");
        let free = ORDER_FREE.iter().any(|phrase| lower.contains(phrase));
        let required = ORDER_REQUIRED.iter().any(|phrase| lower.contains(phrase))
            || lower.contains("flag day") && !lower.contains("no flag day");
        if free || required {
            // An order line must be unnegated outside A67's closed free-order phrases ("no flag
            // day" and "order does not matter" carry their own negation) and name no version other
            // than the requested ones.
            let other = tokens.iter().any(|t| !requested.iter().any(|wanted| names(t, wanted)));
            let rest = ORDER_FREE.iter().fold(lower.clone(), |rest, phrase| rest.replace(phrase, " "));
            if negated(&rest) || other {
                return None;
            }
            if free {
                found.order_free.push(*number);
            }
            if required {
                found.order_required.push(*number);
            }
        }
        if names_both && !negated(&lower) {
            if CAVEATS.iter().any(|cue| lower.contains(cue)) {
                found.caveats.push(*number);
            } else if words(&lower).iter().any(|w| FAILURES.contains(&w.as_str())) {
                found.failures.push(*number);
            }
        }
        index += 1;
    }
    Some((found, both_named))
}

struct Request<'a> {
    versions: &'a [String; 2],
    returned: &'a [Observation],
    wording: Wording,
}

fn prepare(root: &Path, request: &Request<'_>, budget: &ScanBudget<'_>) -> Option<VerifiedFact> {
    let requested: [Vec<&str>; 2] = [request.versions[0].split('.').collect(), request.versions[1].split('.').collect()];
    // Two releases of one major cannot be told apart by this reader (recorded in A67).
    if requested[0][0] == requested[1][0] {
        return None;
    }
    let returned = request.returned;
    let path = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == path).cloned().collect();
    let mut evidence = Evidence::open(root, budget.token(), READ_LIMITS).ok()?;
    let text = evidence.load(&path).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let seen = generated::observed_lines(&text, &observed)?;
    let lines = statement_lines(&text, budget)?;
    let (found, both_named) = scan(&lines, &seen, &requested, budget)?;
    let order_known = !found.order_free.is_empty() || !found.order_required.is_empty();
    let conflicting = !found.order_free.is_empty() && !found.order_required.is_empty();
    let over = [&found.order_free, &found.order_required, &found.caveats, &found.failures].iter().any(|v| v.len() > MAX_CITED);
    if !both_named || !order_known || conflicting || over {
        return None;
    }
    render(&request.wording, &path, request.versions, &found)?.finish(evidence.verify_cited(root)?)
}

fn render(wording: &Wording, path: &str, versions: &[String; 2], found: &Found) -> Option<FactText> {
    let style = if wording.wiki { CitationStyle::Wiki } else { CitationStyle::Code };
    let cite = |t: &mut FactText, first: u32, through: Option<u32>| -> Option<()> {
        let anchor = LineAnchor { first: u64::from(first), through: through.map(u64::from), outside: false };
        t.push(&render_citation(path, Some(anchor), style)?)
    };
    let list = |t: &mut FactText, lines: &[u32]| -> Option<()> {
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                t.literal(", ")?;
            }
            cite(t, *line, None)?;
        }
        Some(())
    };
    let count = |t: &mut FactText, n: usize| -> Option<()> {
        let value = n.to_string();
        t.push(&render_token(TokenKind::Value, &value)?)
    };
    let mut t = FactText::new(wording.max_bytes);
    t.literal("Rollout compatibility")?;
    if wording.prefix {
        t.literal(" (AIRK, read from the working folder)")?;
    }
    t.literal(" for ")?;
    t.push(&render_token(TokenKind::Value, &versions[0])?)?;
    t.literal(" and ")?;
    t.push(&render_token(TokenKind::Value, &versions[1])?)?;
    t.literal(", from the document only:")?;
    if found.order_free.is_empty() {
        t.literal("\n- order: the document requires a rollout order at ")?;
        list(&mut t, &found.order_required)?;
    } else {
        t.literal("\n- order: the document says no rollout order is required at ")?;
        list(&mut t, &found.order_free)?;
    }
    t.literal(".")?;
    if let Some((first, last, rows, columns)) = found.table {
        t.literal("\n- version pairings: a table at ")?;
        cite(&mut t, first, Some(last))?;
        t.literal(" with ")?;
        count(&mut t, rows)?;
        t.literal(" version rows and ")?;
        count(&mut t, columns)?;
        t.literal(" version columns.")?;
    }
    if !found.caveats.is_empty() {
        t.literal("\n- unclassified references naming both versions with rollback or replacement wording: ")?;
        list(&mut t, &found.caveats)?;
        t.literal(".")?;
    }
    if !found.failures.is_empty() {
        t.literal("\n- unclassified references naming both versions with failure wording: ")?;
        list(&mut t, &found.failures)?;
        t.literal(".")?;
    }
    t.literal("\nThese are the document's statements; the code paths they describe are not verified.")?;
    Some(t)
}

/// Whether this event may start a check: the switch, an open request and a Markdown read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_rollout_compatibility && requested && returned.iter().any(|o| is_prose(&o.path) && safe_path(&o.path))
}

/// Keep N4's scan future off the shared hook dispatcher's stack (the C4 pattern).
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
    let (versions, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::RolloutReview, root);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, slot.is_some(), returned) {
            return None;
        }
        let slot = slot?;
        let TaskPayload::RolloutReview(versions) = slot.payload else {
            return None;
        };
        (versions.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, super::budget::FALLBACK_RESERVE) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let (root_path, returned) = (PathBuf::from(root), returned.to_vec());
    let wording = cx.wording;
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |budget| {
            let request = Request { versions: &versions, returned: &returned, wording };
            prepare(&root_path, &request, budget)
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"rollout-compatibility/1",
        &[index.as_bytes(), fact.root().as_os_str().as_encoded_bytes(), fact.text().as_bytes()],
    );
    let id = format!("rollout:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::RolloutReview, root).is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late { HookReply::nothing(HookReason::NothingToAdd) } else { reply }))
}

#[cfg(test)]
mod tests;

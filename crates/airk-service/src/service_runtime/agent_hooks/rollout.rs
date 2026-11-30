// SPDX-License-Identifier: Apache-2.0
//! N4, decision A67: what a rollout guide says about two versions before a compatibility finding.
//!
//! After an explicit rollout or compatibility review that names exactly two product versions and
//! a completed read of a Markdown guide, the returned lines are scanned for four closed kinds of
//! statement, each cited by line:
//!
//! - **order**: "in any order", "in whatever order", "no flag day" or "nothing has to move in
//!   lockstep" say no rollout order is required; "upgrade the hosts first", "must be upgraded
//!   first", "before upgrading the clients" or a flag day say one is. Both kinds refuse.
//! - **pairing table**: a Markdown table whose header cells and first-column cells each name both
//!   requested major versions (`6.x`, `7.0`).
//! - **rollback caveat**: a line that names both majors with replace, downgrade, roll back, back
//!   out or revert.
//! - **failure condition**: a line that names both majors with fail, break or reject.
//!
//! Front matter, fenced code and HTML comments are not statements; unclosed front matter or
//! markup that hides text refuses the document. Fenced code and HTML comments are not statements, and a negated caveat or failure line is not
//! cited. The guide must name both requested majors on its returned lines and state an order;
//! otherwise nothing is delivered. The fact reports what the document says, never that the code
//! behaves that way, and it quotes no prose.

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
const READ_LIMITS: ReadLimits = ReadLimits { files: 1, file_bytes: MAX_DOC_BYTES, total_bytes: MAX_DOC_BYTES };
const SCAN: ScanLimits = ScanLimits { matches: 64 * 1024, bytes: MAX_DOC_BYTES as usize };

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
const NEGATIONS: [&str; 6] = ["not", "never", "no", "cannot", "doesn't", "won't"];

fn words(line: &str) -> Vec<String> {
    line.to_ascii_lowercase()
        .replace(['’', '‘'], "'")
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The majors of the dotted versions on a line (`6.x`, `7.0`, `v6.0.1`), each read once. A
/// version ends at a non-alphanumeric character, so `1.5x` and `net8.0` are not versions.
fn majors(line: &str) -> BTreeSet<u32> {
    let bytes = line.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let head = line[start..i].strip_prefix('v').unwrap_or(&line[start..i]);
        let major_ok = (1..=4).contains(&head.len()) && head.bytes().all(|b| b.is_ascii_digit());
        let preceded = start > 0 && bytes[start - 1] == b'.';
        let mut parts = 0;
        let mut end = i;
        while end < bytes.len() && bytes[end] == b'.' {
            let part = end + 1;
            let mut k = part;
            while k < bytes.len() && bytes[k].is_ascii_alphanumeric() {
                k += 1;
            }
            let text = &line[part..k];
            let ok = text == "x" || (1..=4).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
            if !ok {
                break;
            }
            parts += 1;
            end = k;
        }
        if major_ok && !preceded && parts >= 1 {
            if let Ok(major) = head.parse() {
                out.insert(major);
            }
            i = end;
        }
    }
    out
}

fn major_of(version: &str) -> Option<u32> {
    version.split('.').next()?.parse().ok()
}

/// The fence a line opens: its character and length.
fn fence_of(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let first = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = trimmed.chars().take_while(|c| *c == first).count();
    (count >= 3).then_some((first, count))
}

/// Lines of a closed front-matter block at the top of the file; `None` when it is unclosed.
fn front_matter(text: &str) -> Option<usize> {
    let mut lines = text.lines();
    if lines.next().map(|l| l.trim_start_matches('\u{feff}').trim_end()) != Some("---") {
        return Some(0);
    }
    lines.position(|l| matches!(l.trim_end(), "---" | "...")).map(|at| at + 2)
}

/// Whether a line carries markup that hides it from a reader.
fn hidden(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    ["aria-hidden", " hidden>", " hidden ", " hidden=", "display:none", "display: none"].iter().any(|cue| lower.contains(cue))
}

/// Markdown lines outside front matter and fences (closed only by the opener's character and
/// length), with HTML comments removed; a comment may span lines. Unclosed front matter, or
/// markup that hides text, refuses the whole document.
fn statement_lines(text: &str) -> Option<Vec<(u32, String)>> {
    let skip = front_matter(text)?;
    let mut fence: Option<(char, usize)> = None;
    let mut comment = false;
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate().skip(skip) {
        if hidden(line) {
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
        out.push((index as u32 + 1, visible));
    }
    Some(out)
}

fn first_cell(line: &str) -> Option<&str> {
    let inner = line.trim().strip_prefix('|')?;
    Some(inner.split('|').next()?.trim())
}

#[derive(Default)]
struct Found {
    order_free: Vec<u32>,
    order_required: Vec<u32>,
    table: Option<(u32, u32, usize, usize)>,
    caveats: Vec<u32>,
    failures: Vec<u32>,
}

/// One pass over the returned statement lines.
fn scan(lines: &[(u32, String)], seen: &BTreeSet<u32>, wanted: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<(Found, bool)> {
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
        let lower = line.to_ascii_lowercase().replace(['’', '‘'], "'");
        let line_majors = majors(line);
        let names_both = wanted.is_subset(&line_majors);
        both_named |= names_both;
        // A pairing table: a header row naming both majors, a separator, and rows whose first
        // cells name both majors between them.
        if line.trim_start().starts_with('|') && names_both && found.table.is_none() {
            let separator = lines.get(index + 1).is_some_and(|(_, l)| l.trim().starts_with('|') && l.contains("---"));
            let mut rows = Vec::new();
            let mut end = index + 2;
            while separator && end < lines.len() && lines[end].1.trim_start().starts_with('|') && seen.contains(&lines[end].0) {
                rows.push(&lines[end].1);
                end += 1;
            }
            let row_majors: BTreeSet<u32> = rows.iter().filter_map(|row| first_cell(row)).flat_map(majors).collect();
            if separator && rows.len() >= 2 && wanted.is_subset(&row_majors) {
                let columns = line.matches('|').count().saturating_sub(2);
                found.table = Some((*number, lines[end - 1].0, rows.len(), columns));
                index = end;
                continue;
            }
        }
        let line_words = words(line);
        let negated = line_words.iter().any(|w| NEGATIONS.contains(&w.as_str()));
        // Both kinds are read independently, so one line saying both refuses.
        if ORDER_FREE.iter().any(|phrase| lower.contains(phrase)) {
            found.order_free.push(*number);
        }
        if ORDER_REQUIRED.iter().any(|phrase| lower.contains(phrase))
            || lower.contains("flag day") && !lower.contains("no flag day")
        {
            found.order_required.push(*number);
        }
        if names_both && !negated {
            if CAVEATS.iter().any(|cue| lower.contains(cue)) {
                found.caveats.push(*number);
            } else if line_words.iter().any(|w| FAILURES.contains(&w.as_str())) {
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
    let wanted: BTreeSet<u32> = request.versions.iter().map(|v| major_of(v)).collect::<Option<_>>()?;
    if wanted.len() != 2 {
        return None;
    }
    let returned = request.returned;
    let path = returned.iter().find(|o| is_prose(&o.path) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == path).cloned().collect();
    let mut evidence = Evidence::open(root, budget.token(), READ_LIMITS).ok()?;
    let text = evidence.load(&path).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let seen = generated::observed_lines(&text, &observed)?;
    let lines = statement_lines(&text)?;
    let (found, both_named) = scan(&lines, &seen, &wanted, budget)?;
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
        t.literal("\n- rollback or replacement caveat naming both versions: ")?;
        list(&mut t, &found.caveats)?;
        t.literal(".")?;
    }
    if !found.failures.is_empty() {
        t.literal("\n- failure condition naming both versions: ")?;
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

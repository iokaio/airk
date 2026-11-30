// SPDX-License-Identifier: Apache-2.0
//! Bearing N29 (A49). A prerequisite is proved by explicit cells in one ledger table.
//! A link may name an external ledger row only after a complete index reply confirms the
//! linked file as a candidate. Status is an explicit row marker, never inferred from prose.

use super::budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits, checked_u64};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::evidence::{Evidence, ReadLimits};
use super::proposals;
use super::render::{
    CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::search::{SearchCompleteness, classify, decode_reply};
use super::text::{OperandKind, TextFormat, structural_spans};
use super::{Context, HookReason, HookReply, admit_after_read, generated};
use airk_core::agent_assist::{
    hook::{Observation, line_sha256},
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::{FindKind, Live, Outcome},
};
use airk_core::identity::framed_digest;
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tokio::time::Instant;

const MAX_ITEMS: usize = 200;
const MAX_DEPENDENTS: usize = 8;
const MAX_DEPS: usize = 6;
const MAX_DOCS: usize = 4;
const MAX_SEARCHES: usize = 4;
const SEARCH_LIMIT: usize = 8;
const MAX_LINES: usize = 8_192;
const MAX_LINE_BYTES: usize = 1_024;
const DISCOVERY: ScanLimits = ScanLimits {
    matches: 32_768,
    bytes: 2 * MAX_DOC_BYTES as usize,
};
const VERIFY: ScanLimits = ScanLimits {
    matches: 100_000,
    bytes: MAX_DOC_BYTES as usize * (1 + MAX_DOCS),
};
const PLAN_READ: ReadLimits = ReadLimits {
    files: 1,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: MAX_DOC_BYTES,
};
const LEDGER_READS: ReadLimits = ReadLimits {
    files: 1 + MAX_DOCS,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: VERIFY.bytes as u64,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Complete,
    Pending,
    Open,
}

impl Status {
    fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "done" | "complete" | "completed" => Some(Self::Complete),
            "pending" | "incomplete" => Some(Self::Pending),
            "open" | "todo" => Some(Self::Open),
            _ => None,
        }
    }

    fn phrase(self) -> &'static str {
        match self {
            Self::Complete => "marked complete",
            Self::Pending => "marked pending",
            Self::Open => "marked open",
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Dependency {
    id: String,
    path: Option<String>,
}

struct Row {
    id: String,
    line: u32,
    status: Status,
    condition: bool,
    dependencies: Vec<Dependency>,
}

type Ledger = BTreeMap<String, Row>;

struct Plan {
    path: String,
    digest: String,
    ledgers: Vec<Ledger>,
    observed: BTreeSet<u32>,
    queries: BTreeSet<String>,
}

type Candidates = BTreeMap<String, BTreeSet<String>>;

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    max_bytes: usize,
}

fn ledger_path(path: &str) -> bool {
    safe_path(path)
        && is_prose(path)
        && path.split('/').all(|p| {
            !p.starts_with('.')
                && !["temp", "target"]
                    .iter()
                    .any(|name| p.eq_ignore_ascii_case(name))
        })
        && render_token(TokenKind::Path, path).is_some()
}

fn item_id(text: &str) -> Option<String> {
    if let Some((step, digits)) = text.split_once(' ')
        && step.eq_ignore_ascii_case("step")
        && (1..=3).contains(&digits.len())
        && checked_u64(digits).is_some()
    {
        return Some(format!("Step {digits}"));
    }
    ((2..=16).contains(&text.len())
        && text.as_bytes()[0].is_ascii_uppercase()
        && text
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        && text.bytes().any(|b| b.is_ascii_digit())
        && render_token(TokenKind::Value, text).is_some())
    .then(|| text.to_owned())
}

fn link_path(document: &str, target: &str, budget: &ScanBudget<'_>) -> Option<String> {
    if target.starts_with('/') || target.contains(['#', ':', '\\']) {
        return None;
    }
    let mut parts = budget
        .iter(document.split('/'))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    parts.pop();
    for part in budget.iter(target.split('/')) {
        let part = part.ok()?;
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            "" => return None,
            _ => parts.push(part),
        }
    }
    let linked = parts.join("/");
    (linked != document && ledger_path(&linked)).then_some(linked)
}

fn dependencies(cell: &str, document: &str, budget: &ScanBudget<'_>) -> Option<Vec<Dependency>> {
    if matches!(cell, "" | "-") {
        return Some(Vec::new());
    }
    let list = ["after ", "depends on ", "requires "]
        .iter()
        .find_map(|cue| cell.strip_prefix(cue))?;
    let mut deps = Vec::new();
    for item in budget.iter(list.split(',')) {
        if deps.len() >= MAX_DEPS {
            return None;
        }
        let item = item.ok()?.trim();
        let dep = if let Some(link) = item.strip_prefix('[') {
            let (id, target) = link.split_once("](")?;
            Dependency {
                id: item_id(id)?,
                path: Some(link_path(document, target.strip_suffix(')')?, budget)?),
            }
        } else {
            Dependency {
                id: item_id(item)?,
                path: None,
            }
        };
        if deps.contains(&dep) {
            return None;
        }
        deps.push(dep);
    }
    Some(deps)
}

fn fields<'a>(line: &'a str, budget: &ScanBudget<'_>) -> Option<Option<Vec<&'a str>>> {
    let Some(body) = line
        .strip_prefix('|')
        .and_then(|line| line.strip_suffix('|'))
    else {
        return Some(None);
    };
    Some(Some(
        budget
            .iter(body.split('|').take(5))
            .map(|cell| cell.map(str::trim))
            .collect::<Result<Vec<_>, _>>()
            .ok()?,
    ))
}

fn explicit_test(cell: &str) -> bool {
    cell.strip_prefix("test `")
        .and_then(|tail| tail.strip_suffix("` passes"))
        .is_some_and(|name| render_token(TokenKind::Identifier, name).is_some())
}

/// A Markdown ledger row is either fully live prose, or two live slices around
/// exactly one typed inline-code operand in the explicit test-criterion grammar.
fn row_lines<'s>(text: &'s str, budget: &ScanBudget<'_>) -> Option<Vec<(usize, Cow<'s, str>)>> {
    let spans = structural_spans(text.as_bytes(), TextFormat::Markdown, budget).ok()?;
    let mut operands = budget.iter(spans.operands).peekable();
    let mut prose = budget.iter(spans.live).peekable();
    let mut rows = Vec::new();
    let offset = |piece: &str| piece.as_ptr() as usize - text.as_ptr() as usize;
    let first = |span: &str| {
        let start = offset(span);
        start == 0 || text.as_bytes()[start - 1] == b'\n'
    };
    let last = |span: &str| {
        text.as_bytes()
            .get(offset(span) + span.len())
            .is_none_or(|&byte| matches!(byte, b'\r' | b'\n'))
    };
    while let Some(span) = prose.next() {
        let span = span.ok()?;
        if rows.len() == MAX_LINES {
            return None;
        }
        if first(span.text) && last(span.text) {
            rows.push((span.line, Cow::Borrowed(span.text)));
            continue;
        }
        while operands
            .peek()
            .is_some_and(|item| item.as_ref().is_ok_and(|operand| operand.line < span.line))
        {
            operands.next()?.ok()?;
        }
        if !span.text.trim_start().starts_with('|') {
            continue;
        }
        let operand = operands.next()?.ok()?;
        let right = prose.next()?.ok()?;
        if operand.line != span.line
            || right.line != span.line
            || operand.kind != OperandKind::InlineCode
            || operand.text.contains(['\r', '\n', '|'])
            || !first(span.text)
            || !last(right.text)
            || offset(span.text) + span.text.len() + 1 != offset(operand.text)
            || offset(operand.text) + operand.text.len() + 1 != offset(right.text)
            || !span.text.ends_with("test ")
            || !right.text.starts_with(" passes")
        {
            return None;
        }
        rows.push((
            span.line,
            Cow::Owned(format!(
                "{}\x60{}\x60{}",
                span.text, operand.text, right.text
            )),
        ));
    }
    budget.checkpoint().ok()?;
    Some(rows)
}

/// The accepted ledger grammar is a table with ID, Status, Prerequisites and an optional
/// Completion column. Blank/non-table lines close it; an unsupported row refuses the scan.
fn scan(document: &str, text: &str, budget: &ScanBudget<'_>) -> Option<Vec<Ledger>> {
    let mut ledgers = Vec::new();
    let mut current: Option<Ledger> = None;
    let mut width = 0;
    let mut needs_separator = false;
    let mut items = 0;
    let mut previous = 0;
    for item in budget.iter(row_lines(text, budget)?) {
        let (number, raw) = item.ok()?;
        if number > previous + 1
            && let Some(ledger) = current.take()
        {
            if needs_separator {
                return None;
            }
            ledgers.push(ledger);
        }
        let opening = previous == 0;
        previous = number;
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.contains(['<', '>'])
            || line.contains("{{")
            || line.contains("{%")
            || (opening && (matches!(line, "---" | "+++") || line.starts_with('{')))
        {
            return None;
        }
        let record = fields(line, budget)?;
        if let Some(ledger) = current.as_mut() {
            if let Some(cells) = record.as_deref() {
                if cells.len() != width || line.contains("\\|") {
                    return None;
                }
                if needs_separator {
                    for cell in budget.iter(cells) {
                        let cell = cell.ok()?;
                        if cell.len() < 3 || !cell.bytes().all(|b| b == b'-') {
                            return None;
                        }
                    }
                    needs_separator = false;
                    continue;
                }
                let row = Row {
                    id: item_id(cells[0])?,
                    status: Status::parse(cells[1])?,
                    dependencies: dependencies(cells[2], document, budget)?,
                    condition: cells.get(3).is_some_and(|cell| explicit_test(cell)),
                    line: u32::try_from(number).ok()?,
                };
                if items == MAX_ITEMS || ledger.insert(row.id.clone(), row).is_some() {
                    return None;
                }
                items += 1;
                continue;
            }
            if needs_separator || line.contains('|') {
                return None;
            }
            ledgers.push(current.take()?);
        }
        if let Some(cells) = record {
            let names = budget
                .iter(cells)
                .map(|name| name.map(str::to_ascii_lowercase))
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            if names == ["id", "status", "prerequisites"]
                || names == ["id", "status", "prerequisites", "completion"]
            {
                if ledgers.len() >= MAX_ITEMS {
                    return None;
                }
                width = names.len();
                current = Some(BTreeMap::new());
                needs_separator = true;
            }
        }
    }
    if needs_separator {
        return None;
    }
    ledgers.extend(current);
    Some(ledgers)
}

fn digest(text: &str) -> String {
    framed_digest(b"plan-document/1", &[text.as_bytes()]).to_string()
}

fn observed_rows(
    text: &str,
    path: &str,
    returned: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<BTreeSet<u32>> {
    let mut hashes = BTreeMap::new();
    for item in budget.iter(returned) {
        let item = item.ok()?;
        if item.path != path {
            continue;
        }
        if !item.valid() {
            return None;
        }
        let first = item.first_line?;
        for digest in budget.iter(item.line_sha256.iter().enumerate()) {
            let (offset, digest) = digest.ok()?;
            let number = first.checked_add(u32::try_from(offset).ok()?)?;
            if let Some(previous) = hashes.insert(number, digest)
                && previous != digest
            {
                return None;
            }
        }
    }
    let (&last, _) = hashes.last_key_value()?;
    if last as usize > MAX_LINES {
        return None;
    }
    let mut seen = BTreeSet::new();
    for line in budget.iter(text.split('\n').enumerate().take(last as usize)) {
        let (offset, line) = line.ok()?;
        let number = u32::try_from(offset + 1).ok()?;
        if let Some(&expected) = hashes.get(&number) {
            if line.len() > MAX_LINE_BYTES || line_sha256(line) != *expected {
                return None;
            }
            seen.insert(number);
        }
    }
    (seen.len() == hashes.len()).then_some(seen)
}

fn plan_bounded(root: &Path, returned: &[Observation], budget: &ScanBudget<'_>) -> Option<Plan> {
    let mut files = Evidence::open(root, budget.token(), PLAN_READ).ok()?;
    let mut path = None;
    for item in budget.iter(returned) {
        let item = item.ok()?;
        if ledger_path(&item.path) {
            path = Some(item.path.clone());
            break;
        }
    }
    let path = path?;
    let text = files.load(&path).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let observed = observed_rows(&text, &path, returned, budget)?;
    let ledgers = scan(&path, &text, budget)?;
    let mut queries = BTreeSet::new();
    let mut documents = BTreeSet::new();
    let mut dependents = 0;
    for ledger in budget.iter(&ledgers) {
        let ledger = ledger.ok()?;
        for row in budget.iter(ledger.values()) {
            let row = row.ok()?;
            if !observed.contains(&row.line) || row.dependencies.is_empty() {
                continue;
            }
            dependents += 1;
            if dependents > MAX_DEPENDENTS {
                return None;
            }
            for dep in budget.iter(&row.dependencies) {
                let dep = dep.ok()?;
                if dep.id == row.id {
                    return None;
                }
                if let Some(target) = &dep.path {
                    if (!queries.contains(&dep.id) && queries.len() == MAX_SEARCHES)
                        || (!documents.contains(target) && documents.len() == MAX_DOCS)
                    {
                        return None;
                    }
                    queries.insert(dep.id.clone());
                    documents.insert(target);
                } else if !ledger.contains_key(&dep.id) {
                    return None;
                }
            }
        }
    }
    if dependents == 0 {
        return None;
    }
    Some(Plan {
        path,
        digest: digest(&text),
        ledgers,
        observed,
        queries,
    })
}

fn docs_of(reply: Value, id: &str, budget: &ScanBudget<'_>) -> Option<BTreeSet<String>> {
    let reply = decode_reply(reply)?;
    let SearchCompleteness::Complete(proof) = classify(&reply, SEARCH_LIMIT) else {
        return None;
    };
    let reply = proof.reply();
    let expected = if reply.results.is_empty() {
        Outcome::NothingFound
    } else {
        Outcome::Found
    };
    if reply.query != id
        || reply.kind != Some(FindKind::Text)
        || reply.outcome != expected
        || !reply.changed.is_empty()
    {
        return None;
    }
    let mut documents = BTreeSet::new();
    for hit in budget.iter(&reply.results) {
        let hit = hit.ok()?;
        if hit.kind != FindKind::Text
            || hit.line == 0
            || hit.live != Live::Current
            || !safe_path(&hit.path)
        {
            return None;
        }
        if is_prose(&hit.path) {
            if !ledger_path(&hit.path) {
                return None;
            }
            documents.insert(hit.path.clone());
        }
    }
    Some(documents)
}

fn push_id(fact: &mut FactText, id: &str) -> Option<()> {
    if let Some(number) = id.strip_prefix("Step ") {
        fact.literal("Step ")?;
        fact.push(&render_token(TokenKind::Value, number)?)
    } else {
        fact.push(&render_token(TokenKind::Value, id)?)
    }
}

fn write_row(fact: &mut FactText, path: &str, row: &Row, style: CitationStyle) -> Option<()> {
    push_id(fact, &row.id)?;
    fact.literal(" ")?;
    let line = LineAnchor {
        first: u64::from(row.line),
        through: None,
        outside: false,
    };
    fact.push(&render_citation(path, Some(line), style)?)?;
    fact.literal(" is ")?;
    fact.literal(row.status.phrase())
}

/// Read only the explicitly linked ledgers. A same-name row in another file is no witness.
fn finish_bounded(
    root: &Path,
    plan: &Plan,
    candidates: &Candidates,
    style: Style,
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let mut files = Evidence::open(root, budget.token(), LEDGER_READS).ok()?;
    let text = files.load(&plan.path).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    if digest(&text) != plan.digest {
        return None;
    }
    let style_cite = if style.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let mut extra = BTreeMap::<&str, Vec<Ledger>>::new();
    let mut fact = FactText::new(style.max_bytes);
    fact.literal("Prerequisites stated in the read ledger:")?;
    let mut findings = false;
    for ledger in budget.iter(&plan.ledgers) {
        let ledger = ledger.ok()?;
        let rows = budget
            .iter(ledger.values())
            .map(|row| row.map(|row| (row.line, row)))
            .collect::<Result<BTreeMap<_, _>, _>>()
            .ok()?;
        for candidate in budget.iter(rows.into_values()) {
            let row = candidate.ok()?;
            if !plan.observed.contains(&row.line) || row.dependencies.is_empty() {
                continue;
            }
            fact.literal("\n- ")?;
            write_row(&mut fact, &plan.path, row, style_cite)?;
            for item in budget.iter(&row.dependencies) {
                let dep = item.ok()?;
                let (path, prerequisite) = if let Some(path) = dep.path.as_deref() {
                    if !candidates.get(&dep.id)?.contains(path) {
                        return None;
                    }
                    if let std::collections::btree_map::Entry::Vacant(entry) = extra.entry(path) {
                        let body = files.load(path).ok()??;
                        entry.insert(scan(path, &body, budget)?);
                    }
                    let mut found = None;
                    for candidate in budget.iter(extra.get(path)?) {
                        if let Some(one) = candidate.ok()?.get(&dep.id)
                            && found.replace(one).is_some()
                        {
                            return None;
                        }
                    }
                    (path, found?)
                } else {
                    (plan.path.as_str(), ledger.get(&dep.id)?)
                };
                findings |= prerequisite.status != Status::Complete || !prerequisite.condition;
                fact.literal("\n  Prerequisite ")?;
                write_row(&mut fact, path, prerequisite, style_cite)?;
                if prerequisite.condition {
                    fact.literal(". The cited row records a test criterion.")?;
                }
            }
        }
    }
    if !findings {
        return None;
    }
    fact.finish(files.verify_cited(root)?)
}

fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_plan_prerequisites
        && returned
            .iter()
            .any(|observation| ledger_path(&observation.path))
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
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, returned) {
            return None;
        }
        hooks
            .sessions
            .task_slot(cx.key, TaskKind::PlanCheck, root)
            .filter(|slot| *slot.payload == TaskPayload::PlanCheck)?
            .id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let observed = returned.to_vec();
    let Ok(Some(plan)) = job
        .blocking(DISCOVERY, {
            let root_path = root_path.clone();
            move |budget| plan_bounded(&root_path, &observed, budget)
        })
        .await
    else {
        return nothing();
    };
    let mut replies = Vec::with_capacity(plan.queries.len());
    for id in &plan.queries {
        let Ok(Some(Some(reply))) = job
            .search(Box::pin(proposals::find(
                cx,
                index,
                id,
                "text",
                SEARCH_LIMIT,
                cutoff,
            )))
            .await
        else {
            return nothing();
        };
        replies.push((id.clone(), reply));
    }
    let style = Style {
        wiki: cx.wording.wiki,
        max_bytes: cx.wording.max_bytes,
    };
    let Ok(Some(fact)) = job
        .blocking(VERIFY, move |budget| {
            let mut candidates = Candidates::new();
            for reply in budget.iter(replies) {
                let (id, reply) = reply.ok()?;
                let docs = docs_of(reply, &id, budget)?;
                candidates.insert(id, docs);
            }
            finish_bounded(&root_path, &plan, &candidates, style, budget)
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"plan-prerequisites/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("plan:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::PlanCheck, root)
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

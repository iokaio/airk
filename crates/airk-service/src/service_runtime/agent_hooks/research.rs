// SPDX-License-Identifier: Apache-2.0
//! Bearing N35 (A50). Count explicit current-turn citations to one verified, single-run
//! tabular result artifact once. Shared wording, publications and report paths cannot prove
//! that two sources refer to the same experiment.

#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits, checked_u64},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token},
    text::{TextFormat, live_spans},
};
use airk_core::agent_assist::{
    hook::{Observation, line_sha256},
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::{collections::BTreeMap, path::Path};
use tokio::time::Instant;

const MAX_SOURCES: usize = 6;
const MAX_ARTIFACTS: usize = 16;
const MAX_LINES: usize = 1_000;
const MAX_LINE_BYTES: usize = 2_000;
const MAX_SOURCE_LINES: usize = 8_192;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_TOTAL_BYTES: u64 = 1024 * 1024;
const MAX_COLUMNS: usize = 16;
const SCAN: ScanLimits = ScanLimits {
    matches: 100_000,
    bytes: MAX_TOTAL_BYTES as usize,
};
const READS: ReadLimits = ReadLimits {
    files: MAX_SOURCES + MAX_ARTIFACTS,
    file_bytes: MAX_FILE_BYTES,
    total_bytes: MAX_TOTAL_BYTES,
};

type Observed = BTreeMap<String, BTreeMap<u32, String>>;
type Citations = BTreeMap<String, BTreeMap<String, u32>>;

fn safe_path(path: &str) -> bool {
    path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !["temp", "target"]
                    .iter()
                    .any(|name| part.eq_ignore_ascii_case(name))
        })
        && !secret_marker(path)
}

fn source_file(path: &str) -> bool {
    safe_path(path)
        && [".md", ".markdown", ".txt"]
            .iter()
            .any(|ext| path.to_ascii_lowercase().ends_with(ext))
}

fn eligible(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_research_sources && returned.iter().any(|item| source_file(&item.path))
}

fn separator(path: &str) -> Option<char> {
    if path.ends_with(".csv") {
        Some(',')
    } else if path.ends_with(".tsv") {
        Some('\t')
    } else {
        None
    }
}

fn normalized(base: &str, target: &str) -> Option<String> {
    if target.starts_with('/') || separator(target).is_none() {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    let path = parts.join("/");
    safe_path(&path).then_some(path)
}

/// Resolve one standalone Markdown link. Prefixes, quoted or inline code links, fragments,
/// images and incidental prose references cannot nominate an artifact.
fn result_link(source: &str, line: &str) -> Option<String> {
    let rest = line.strip_prefix("Results: ").unwrap_or(line);
    let (label, target) = rest.strip_prefix('[')?.split_once("](")?;
    if label.is_empty() || label.contains(['[', ']', '\"', '\'', '`']) {
        return None;
    }
    normalized(source, target.strip_suffix(')')?)
}

/// Verify the returned lines, then read citations from the shared Markdown reader's live spans
/// (A68). A citation must be the whole physical line as one live span, so fences, indented code,
/// inline code, comments and quotations cannot nominate an artifact. The physical line is used
/// only to verify the observed hashes and to refuse hidden or uncertain markup, templates and
/// front matter.
fn add_source(
    evidence: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    path: &str,
    observed: &BTreeMap<u32, String>,
    citations: &mut Citations,
) -> Option<()> {
    if observed.is_empty() || observed.len() > MAX_LINES {
        return None;
    }
    let text = evidence.load(path).ok()??;
    let mut lines = Vec::new();
    for raw in budget.iter(text.lines()) {
        let raw = raw.ok()?;
        if raw.len() > MAX_LINE_BYTES || lines.len() >= MAX_SOURCE_LINES {
            return None;
        }
        lines.push(raw);
    }
    if lines.is_empty() {
        return None;
    }
    let spans = live_spans(
        text.as_bytes(),
        1..=lines.len(),
        TextFormat::Markdown,
        budget,
    )
    .ok()?;
    let mut live: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    for span in budget.iter(spans) {
        let span = span.ok()?;
        live.entry(span.line).or_default().push(span.text);
    }
    let mut verified = 0;
    let mut opening = true;
    for item in budget.iter(lines.iter().enumerate()) {
        let (index, raw) = item.ok()?;
        let number = u32::try_from(index + 1).ok()?;
        let observed = if let Some(hash) = observed.get(&number) {
            if line_sha256(raw) != *hash {
                return None;
            }
            verified += 1;
            true
        } else {
            false
        };
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        // Front matter opens at column 0 of the first nonblank line. An indented first line is
        // a Markdown code block, which the shared reader marks inert, so it is not metadata.
        let head = raw.trim_start_matches('\u{feff}').trim_end();
        if opening && (matches!(head, "---" | "+++") || head.starts_with('{')) {
            return None;
        }
        opening = false;
        // The shared reader decides inertness: a fenced, indented, commented or quoted line has
        // no live span and cannot veto. Markup or template syntax on a live line refuses.
        let Some(spans) = live.get(&(index + 1)) else {
            continue;
        };
        if line.contains(['<', '>']) || line.contains("{{") || line.contains("{%") {
            return None;
        }
        if observed
            && let [span] = spans.as_slice()
            && span.trim_start_matches('\u{feff}').trim() == line
            && let Some(target) = result_link(path, line)
        {
            budget.charge_matches(1).ok()?;
            citations
                .entry(target)
                .or_default()
                .entry(path.to_owned())
                .or_insert(number);
            if citations.len() > MAX_ARTIFACTS {
                return None;
            }
        }
    }
    (verified == observed.len()).then_some(())
}

/// A finite decimal measurement: an optional sign, an integer part the shared checked parser
/// accepts (at most 20 digits, no larger than u64::MAX) and an optional fraction of 1 to 20
/// ASCII digits, which is never given an integer value.
fn measurement(value: &str) -> bool {
    let unsigned = value.strip_prefix(['-', '+']).unwrap_or(value);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    checked_u64(whole).is_some()
        && (1..=20).contains(&fraction.len())
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn simple_field(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+_-".contains(&b))
}

/// A narrow, unquoted CSV/TSV subset. Every row must name the same run in exactly one
/// run_id or experiment_id column and carry a numeric measurement.
fn single_run(text: &str, separator: char, budget: &ScanBudget<'_>) -> Option<()> {
    let mut lines = budget.iter(text.lines());
    let header = lines.next()?.ok()?;
    if header.len() > MAX_LINE_BYTES {
        return None;
    }
    let names: Vec<_> = header.split(separator).take(MAX_COLUMNS + 1).collect();
    if !(2..=MAX_COLUMNS).contains(&names.len())
        || names
            .iter()
            .enumerate()
            .any(|(i, name)| !simple_field(name) || names[..i].contains(name))
    {
        return None;
    }
    let mut ids = names
        .iter()
        .enumerate()
        .filter(|(_, name)| matches!(**name, "experiment_id" | "run_id"));
    let (column, _) = ids.next()?;
    if ids.next().is_some() {
        return None;
    }
    let mut known = None;
    for row in lines {
        let row = row.ok()?;
        if row.len() > MAX_LINE_BYTES {
            return None;
        }
        let mut fields = 0;
        let mut measured = false;
        for field in budget.iter(row.split(separator).enumerate()) {
            let (i, value) = field.ok()?;
            if i >= names.len() || !simple_field(value) {
                return None;
            }
            fields += 1;
            if i == column {
                if known.is_some_and(|id| id != value) {
                    return None;
                }
                known = Some(value);
            } else {
                measured |= measurement(value);
            }
        }
        if fields != names.len() || !measured {
            return None;
        }
    }
    known.map(|_| ())
}

fn build_fact(
    root: &Path,
    observed: &Observed,
    budget: &ScanBudget<'_>,
    max_bytes: usize,
    style: CitationStyle,
) -> Option<super::render::VerifiedFact> {
    if !(2..=MAX_SOURCES).contains(&observed.len()) {
        return None;
    }
    let mut evidence = Evidence::open(root, budget.token(), READS).ok()?;
    let mut citations = BTreeMap::new();
    for entry in budget.iter(observed) {
        let (path, lines) = entry.ok()?;
        add_source(&mut evidence, budget, path, lines, &mut citations)?;
    }
    let mut fact = FactText::new(max_bytes);
    let mut count = 0;
    for entry in budget.iter(citations) {
        let (path, sources) = entry.ok()?;
        if sources.len() < 2 {
            continue;
        }
        let artifact = evidence.load(&path).ok()??;
        budget.charge_bytes(artifact.len()).ok()?;
        single_run(&artifact, separator(&path)?, budget)?;
        fact.push(&render_token(TokenKind::Value, &sources.len().to_string())?)?;
        fact.literal(" current-turn sources cite the same single-run result ")?;
        fact.push(&render_citation(&path, None, style)?)?;
        fact.literal(". Count this result artifact once. Citations: ")?;
        for entry in budget.iter(sources.into_iter().enumerate()) {
            let (index, (source, line)) = entry.ok()?;
            if index > 0 {
                fact.literal(", ")?;
            }
            let anchor = LineAnchor {
                first: u64::from(line),
                through: None,
                outside: false,
            };
            fact.push(&render_citation(&source, Some(anchor), style)?)?;
        }
        fact.literal(".\n")?;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    fact.finish(evidence.verify_cited(root)?)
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
    let (observed, slot_id, turn, generation) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::Research, root)?;
        if !matches!(slot.payload, TaskPayload::Research) {
            return None;
        }
        let observed = hooks.sessions.research_reads(
            cx.key,
            root,
            slot.turn,
            source_file,
            MAX_SOURCES + 1,
            MAX_LINES + 1,
        )?;
        (observed.lines, slot.id, slot.turn, observed.generation)
    };
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let (root_path, wording) = (Path::new(root).to_owned(), cx.wording);
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |budget| {
            build_fact(&root_path, &observed, budget, wording.max_bytes, style)
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"research-sources/2",
        &[
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("research:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::Research, root)
                .is_some_and(|slot| slot.id == slot_id)
                && sessions.research_reads_current(cx.key, turn, generation)
        },
    );
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

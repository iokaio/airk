// SPDX-License-Identifier: Apache-2.0
//! N3, decision A40: match each acceptance criterion to where its named identifiers occur.
//!
//! After an explicit `review_acceptance` request and a completed read of a Markdown requirements or
//! acceptance document, the lines of the returned span are scanned mechanically for criteria:
//!
//! - a list item under a heading that names "acceptance" or "criteria";
//! - operative prose with `MUST`, `SHALL` or `REQUIRED` in capitals;
//! - a paragraph that opens with a bold label such as `**R1.**` or `**R1-T2.**`.
//!
//! Each carries its identifier (the label, a requirement identifier token, or the one of its
//! heading) and its exception lines: the N34 exception cues and exclusion cues such as "outside
//! this requirement" or "deferred". The shared layout attaches an exclusion on a criterion's own
//! line to that criterion; one that names criterion identifiers to those criteria; any other to
//! the single criterion of its paragraph or section. An exclusion that could belong to several
//! criteria delivers nothing. A status marker counts only inside the criterion's own section.
//!
//! The backticked identifiers and quoted literals of the criterion's non-exception sentences are
//! searched in the index, at most six searches for the whole document, inside one resolution.
//! After the searches the document and every hit path are reopened through the rooted reader: a
//! hit whose file is gone, changed, too large, shorter than the hit line or without the searched
//! text delivers nothing. Every hit is classed as code, test (`tests.rs`, `*_tests.rs`, `tests/`)
//! or document.
//!
//! Output holds identifiers, paths, lines and closed words, never criterion prose. A hit is an
//! index locator for the named identifier, not evidence about the change under review, and "no
//! reference found" is not a missing feature: a requirement can be met indirectly. A document
//! with no criterion, an unreadable or stale file, a credential-like identifier, a failed search
//! or any bound exceeded delivers nothing.
//!
//! Recorded exception: the files of a review range are not in the source; the review is of the
//! requirement document and the index, and only Markdown documents are read.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{Markers, nearest, statuses_within};
use super::evidence::{Evidence, ReadLimits};
use super::layout::{self, Expiry, Note, Rules};
use super::obligations::{self, Day, NOT_IDENTIFIERS};
use super::proposals;
use super::render::{
    AbsenceClaim, CitationStyle, ClaimText, LineAnchor, TokenKind, VerifiedFact, render_citation,
    render_token,
};
use super::search::{SearchCompleteness, classify, decode_reply};
use super::{Context, HookReason, HookReply, admit_after_read, generated};
use airk_core::agent_assist::{
    FileRole,
    hook::Observation,
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::{FindKind, FindReply, Outcome},
};
use airk_core::identity::framed_digest;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use tokio::time::Instant;

const MAX_CRITERIA: usize = 8;
const MAX_EXCEPTIONS: usize = 3;
const MAX_TOKENS: usize = 4;
const MAX_SEARCHES: usize = 6;
const SEARCH_LIMIT: usize = 8;
const MAX_SHOWN: usize = 2;
const MAX_LINES: usize = 60_000;
const SCAN: ScanLimits = ScanLimits {
    matches: 2 * MAX_LINES + 4096,
    bytes: 8 * 1024 * 1024,
};
const DOC_READS: ReadLimits = ReadLimits {
    files: 1,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: MAX_DOC_BYTES,
};
const HIT_READS: ReadLimits = ReadLimits {
    files: 1 + MAX_SEARCHES * SEARCH_LIMIT,
    file_bytes: 1024 * 1024,
    total_bytes: 6 * 1024 * 1024,
};

struct Criterion {
    line: u32,
    id: Option<String>,
    exceptions: Vec<Note>,
    tokens: Vec<String>,
    omitted: bool,
    status: Option<(u32, &'static str)>,
    open: Option<u32>,
}

struct Plan {
    doc: String,
    digest: String,
    criteria: Vec<Criterion>,
    queries: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Code,
    Test,
    Doc,
}

/// One search: its hits outside the requirement document, and the reply that proves it complete.
struct Searched {
    hits: Vec<Hit>,
    reply: FindReply,
}

#[derive(Clone, PartialEq, Eq)]
struct Hit {
    path: String,
    line: u32,
    class: Class,
}

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

fn exclusion(clause: &str) -> bool {
    if obligations::obligation(clause) {
        return false;
    }
    let lower = clause.to_ascii_lowercase();
    let prose = lower.trim_start_matches([' ', '\t', '-', '*', '+']);
    let words: Vec<_> = prose
        .split_whitespace()
        .map(|word| word.trim_matches([',', '.', ';', ':', '*', '(', ')']))
        .filter(|word| !word.is_empty())
        .collect();
    if words.iter().any(|word| {
        matches!(
            *word,
            "if" | "unless" | "whether" | "when" | "while" | "but" | "that" | "which"
        )
    }) {
        return false;
    }
    if let Some((label, text)) = prose.split_once(':')
        && matches!(
            label.trim_end_matches([' ', '*']),
            "deferred" | "out of scope" | "out-of-scope" | "not in scope"
        )
        && !text.trim().is_empty()
    {
        return true;
    }

    let Some(verb) = words.iter().position(|word| matches!(*word, "is" | "are")) else {
        return false;
    };
    if verb == 0 {
        return false;
    }
    let tail = &words[verb + 1..];
    let end = tail
        .iter()
        .position(|word| {
            matches!(
                *word,
                "until" | "till" | "through" | "expires" | "expiry" | "expiration"
            )
        })
        .unwrap_or(tail.len());
    let scope_noun = |word| matches!(word, "requirement" | "scope" | "feature" | "proposal");
    match &tail[..end] {
        ["out", "of", "scope"] | ["out-of-scope"] | ["not", "in", "scope"] => true,
        ["deferred"] => words[verb] == "is",
        ["deferred", "to", _, ..] => true,
        ["outside", "this", noun] => scope_noun(noun),
        ["outside", "this", modifier, noun] => {
            modifier.bytes().all(|byte| byte.is_ascii_alphabetic()) && scope_noun(noun)
        }
        _ => false,
    }
}

fn exception_line(operative: &str) -> bool {
    obligations::exception(operative) || operative.split(". ").any(exclusion)
}

/// A paragraph's opening bold label such as `**R1.**` or `**R1-T2.**`, after any anchor.
fn bold_label(line: &str) -> Option<String> {
    let mut rest = line.trim_start();
    while rest.starts_with('<') {
        rest = rest[rest.find('>')? + 1..].trim_start();
    }
    let rest = rest.strip_prefix("**")?;
    let end = rest.find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'))?;
    let label = &rest[..end];
    let closes = rest[end..].starts_with(['.', ':']) || rest[end..].starts_with("**");
    (closes && label_like(label)).then(|| label.to_owned())
}

/// The grammar of a criterion label: 2 to 16 capitals, digits and hyphens with a letter and a digit.
fn label_like(word: &str) -> bool {
    (2..=16).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        && word.bytes().any(|b| b.is_ascii_uppercase())
        && word.bytes().any(|b| b.is_ascii_digit())
        && !word.starts_with('-')
        && !word.ends_with('-')
        && !word
            .split('-')
            .next()
            .is_some_and(|prefix| NOT_IDENTIFIERS.contains(&prefix))
}

fn list_item(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with(['-', '*', '+'])
        || line.split_once(['.', ')']).is_some_and(|(n, rest)| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with(' ')
        })
}

fn criterion_heading(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.contains("acceptance") || lower.contains("criteria")
}

/// A criterion is a labelled paragraph, an obligation, or a list item under an acceptance heading;
/// a line that only states an exception or exclusion is attached to a criterion, never one itself.
fn picks(line: &str, title: &str) -> bool {
    let sight = obligations::operative(line);
    let obligation = obligations::obligation(&sight);
    if exception_line(&sight) && !obligation && bold_label(line).is_none() {
        return false;
    }
    bold_label(line).is_some() || obligation || (list_item(line) && criterion_heading(title))
}

fn id_of(text: &str) -> Option<String> {
    bold_label(text).or_else(|| obligations::identifiers(text).into_iter().next())
}

/// The criterion identifiers an exclusion line names, by the grammar of both label forms.
fn named(line: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        let word = word.trim_matches('-');
        if (label_like(word) || !obligations::identifiers(word).is_empty())
            && !found.iter().any(|known| known == word)
        {
            found.push(word.to_owned());
        }
    }
    found
}

const RULES: Rules = Rules {
    operative: obligations::operative,
    picks,
    id: id_of,
    named,
    exception: exception_line,
    expiry: obligations::expiry,
};

fn token_ok(token: &str, spaces: bool) -> bool {
    let range = if spaces { 3..=48 } else { 2..=64 };
    range.contains(&token.len())
        && token.bytes().any(|b| b.is_ascii_alphabetic())
        && !token.contains(['`', '"', '<', '>'])
        && (spaces || !token.contains(char::is_whitespace))
        && (!spaces || token.split_whitespace().count() <= 4)
}

/// The backticked identifiers and quoted literals of a line's non-exception sentences.
fn tokens(line: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |token: &str, spaces: bool| {
        let token = token.trim().trim_end_matches("()");
        if token_ok(token, spaces) && !found.iter().any(|known| known == token) {
            found.push(token.to_owned());
        }
    };
    for sentence in line
        .split(". ")
        .filter(|s| !exception_line(&obligations::operative(s)))
    {
        let plain = sentence.replace(['\u{201c}', '\u{201d}'], "\"");
        let parts: Vec<&str> = plain.split('`').collect();
        let closed = parts.len() % 2 == 1;
        for (index, part) in parts.iter().enumerate() {
            if closed && index % 2 == 1 {
                add(part, false);
            }
        }
        let outside: String = parts
            .iter()
            .enumerate()
            .filter(|(index, _)| !closed || index % 2 == 0)
            .map(|(_, part)| *part)
            .collect::<Vec<_>>()
            .join(" ");
        let quotes: Vec<&str> = outside.split('"').collect();
        if quotes.len() % 2 == 1 {
            for (index, part) in quotes.iter().enumerate() {
                if index % 2 == 1 {
                    add(part, true);
                }
            }
        }
    }
    found
}

/// At most `MAX_SEARCHES` distinct tokens, taking the first token of every criterion before any second.
fn queries(criteria: &[Criterion]) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    for rank in 0..MAX_TOKENS {
        for criterion in criteria {
            if let Some(token) = criterion.tokens.get(rank)
                && chosen.len() < MAX_SEARCHES
                && !chosen.contains(token)
            {
                chosen.push(token.clone());
            }
        }
    }
    chosen
}

fn doc_digest(text: &str) -> String {
    framed_digest(b"acceptance-document/1", &[text.as_bytes()]).to_string()
}

fn plan_bounded(root: &Path, returned: &[Observation], budget: &ScanBudget<'_>) -> Option<Plan> {
    let mut reader = Evidence::open(root, budget.token(), DOC_READS).ok()?;
    let doc = returned
        .iter()
        .find(|o| is_prose(&o.path) && safe_path(&o.path))?
        .path
        .clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc).cloned().collect();
    let text = reader.load(&doc).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let span = generated::observed_lines(&text, &observed)?;
    let lay = layout::layout(&text, MAX_LINES, |line| bold_label(line).is_some(), budget)?;
    // Status markers and open-question ranges come from the live text only.
    let (markers, open): (Markers, Vec<(u32, u32)>) = statuses_within(&lay.live_text(), budget)?;
    let items = layout::collect(&lay, &span, &RULES, MAX_CRITERIA, MAX_EXCEPTIONS, budget)?;
    let mut criteria = Vec::new();
    for item in items {
        budget.token().checkpoint().ok()?;
        let mut all = tokens(&lay.lines[item.line as usize - 1]);
        let omitted = all.len() > MAX_TOKENS;
        all.truncate(MAX_TOKENS);
        // The markers of the criterion's own section; the rescan per criterion is charged.
        let mut own: Markers = Vec::new();
        for each in budget.iter(markers.iter().copied()) {
            let (at, status) = each.ok()?;
            if at
                .checked_sub(1)
                .and_then(|n| lay.meta.get(n as usize))
                .is_some_and(|meta| meta.section == item.section)
            {
                own.push((at, status));
            }
        }
        criteria.push(Criterion {
            line: item.line,
            id: item.id,
            exceptions: item.exceptions,
            tokens: all,
            omitted,
            status: nearest(&own, item.line).map(|(at, status)| (at, status.word())),
            open: open
                .iter()
                .find(|(s, e)| (*s..=*e).contains(&item.line))
                .map(|(s, _)| *s),
        });
    }
    let screened = criteria.iter().filter_map(|c| c.id.as_deref()).chain(
        criteria
            .iter()
            .flat_map(|c| c.tokens.iter().map(String::as_str)),
    );
    if screened.into_iter().any(secret_marker) {
        return None;
    }
    let queries = queries(&criteria);
    Some(Plan {
        doc,
        digest: doc_digest(&text),
        criteria,
        queries,
    })
}

fn test_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or("");
    path.split('/').any(|part| part == "tests") || name == "tests.rs" || name.ends_with("_tests.rs")
}

fn class_of(path: &str, role: FileRole) -> Class {
    if role == FileRole::Test || test_path(path) {
        Class::Test
    } else if role == FileRole::Document || is_prose(path) {
        Class::Doc
    } else {
        Class::Code
    }
}

/// The hits of one text search for `query`. Only a reply that `search::classify` proves complete
/// is kept, so every later absence statement has its proof.
fn hits_of(reply: Value, query: &str, doc: &str) -> Option<Searched> {
    let reply: FindReply = decode_reply(reply)?;
    let consistent = match reply.outcome {
        Outcome::Found => !reply.results.is_empty(),
        Outcome::NothingFound => reply.results.is_empty(),
        Outcome::NotIndexed => false,
    };
    if !consistent || reply.query != query || reply.kind != Some(FindKind::Text) {
        return None;
    }
    let SearchCompleteness::Complete(_) = classify(&reply, SEARCH_LIMIT) else {
        return None;
    };
    let mut found = Vec::new();
    for item in &reply.results {
        if item.path == doc {
            continue;
        }
        if !safe_path(&item.path) {
            return None;
        }
        let line = u32::try_from(item.line).ok()?;
        let class = class_of(&item.path, item.role);
        let hit = Hit {
            path: item.path.clone(),
            line,
            class,
        };
        if !found.contains(&hit) {
            found.push(hit);
        }
    }
    Some(Searched { hits: found, reply })
}

/// Reopen the document and every hit after the searches, then render and verify what is cited.
fn finish_bounded(
    root: &Path,
    style: Style,
    today: Day,
    plan: &Plan,
    hits: &BTreeMap<String, Searched>,
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let mut reader = Evidence::open(root, budget.token(), HIT_READS).ok()?;
    let text = reader.load(&plan.doc).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    if doc_digest(&text) != plan.digest {
        return None;
    }
    for (query, found) in hits {
        for hit in &found.hits {
            budget.charge_matches(1).ok()?;
            let body = reader.load(&hit.path).ok()??;
            budget.charge_bytes(body.len()).ok()?;
            if hit.line == 0
                || hit.line as usize > body.lines().count()
                || !body.contains(query.as_str())
            {
                return None;
            }
        }
    }

    let cite_style = if style.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let at = |path: &str, line: u32| {
        render_citation(
            path,
            Some(LineAnchor {
                first: u64::from(line),
                through: None,
                outside: false,
            }),
            cite_style,
        )
    };
    let mut out = ClaimText::new(style.max_bytes);
    out.literal("Acceptance review of ")?;
    out.push(&render_citation(&plan.doc, None, CitationStyle::Code)?)?;
    if style.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal(", as of ")?;
    out.push(&render_token(TokenKind::Value, &show(today))?)?;
    out.literal("; criteria: ")?;
    out.push(&render_token(
        TokenKind::Value,
        &plan.criteria.len().to_string(),
    )?)?;
    out.literal("; searches: ")?;
    out.push(&render_token(TokenKind::Value, &hits.len().to_string())?)?;
    out.literal(".")?;
    for criterion in &plan.criteria {
        budget.token().checkpoint().ok()?;
        out.literal("\n- ")?;
        match &criterion.id {
            Some(id) => out.push(&render_token(TokenKind::Value, id)?)?,
            None => out.literal("criterion")?,
        }
        out.literal(" ")?;
        out.push(&at(&plan.doc, criterion.line)?)?;
        if let Some((line, status)) = criterion.status {
            out.literal("; status ")?;
            out.literal(status)?;
            out.literal(" (marker ")?;
            out.push(&at(&plan.doc, line)?)?;
            out.literal(")")?;
        }
        if let Some(start) = criterion.open {
            out.literal("; inside open questions (")?;
            out.push(&at(&plan.doc, start)?)?;
            out.literal(")")?;
        }
        for note in &criterion.exceptions {
            out.literal("\n  exception or exclusion ")?;
            out.push(&at(&plan.doc, note.line)?)?;
            match note.expiry {
                Expiry::Dated(day) if day < today => {
                    out.literal("; expired (")?;
                    out.push(&render_token(TokenKind::Value, &show(day))?)?;
                    out.literal(")")?;
                }
                Expiry::Dated(day) => {
                    out.literal("; in force until ")?;
                    out.push(&render_token(TokenKind::Value, &show(day))?)?;
                }
                Expiry::Unclear { .. } => out.literal("; expiry unclear")?,
                Expiry::Unstated => {}
            }
        }
        if criterion.tokens.is_empty() {
            out.literal("\n  names nothing to search")?;
            continue;
        }
        let searched = criterion
            .tokens
            .iter()
            .filter(|t| hits.contains_key(*t))
            .count();
        let mut seen: Vec<&Hit> = Vec::new();
        for token in criterion.tokens.iter().filter(|t| hits.contains_key(*t)) {
            for hit in &hits[token].hits {
                if !seen.contains(&hit) {
                    seen.push(hit);
                }
            }
        }
        for (class, label) in [
            (Class::Code, "\n  referenced in code at "),
            (Class::Test, "\n  referenced in tests at "),
            (Class::Doc, "\n  referenced in docs at "),
        ] {
            let places: Vec<&&Hit> = seen
                .iter()
                .filter(|h| h.class == class)
                .take(MAX_SHOWN)
                .collect();
            if places.is_empty() {
                continue;
            }
            out.literal(label)?;
            for (index, hit) in places.into_iter().enumerate() {
                if index > 0 {
                    out.literal(", ")?;
                }
                out.push(&at(&hit.path, hit.line)?)?;
            }
        }
        let complete = searched == criterion.tokens.len() && !criterion.omitted;
        // Every identifier was searched and each reply was proved complete when it was kept.
        let proof = criterion.tokens.first().and_then(|token| {
            match classify(&hits.get(token)?.reply, SEARCH_LIMIT) {
                SearchCompleteness::Complete(proof) => Some(proof),
                SearchCompleteness::Incomplete => None,
            }
        });
        if !complete {
            out.literal("\n  search incomplete for its identifiers (search limit)")?;
        } else if seen.is_empty() {
            out.literal("\n  its identifiers: ")?;
            out.absence(AbsenceClaim::NotFound, &proof?)?;
        } else if seen.iter().all(|hit| hit.class == Class::Doc) {
            out.literal("\n  code and tests: ")?;
            out.absence(AbsenceClaim::NotFound, &proof?)?;
        }
    }
    out.literal("\nA requirement can be met indirectly.")?;
    out.literal("\nA reference is an index locator for a named identifier, not evidence about the change under review.")?;
    out.finish(reader.verify_cited(root)?)
}

fn show(day: Day) -> String {
    format!("{:04}-{:02}-{:02}", day.0, day.1, day.2)
}

#[cfg(test)]
fn plan(
    root: &Path,
    returned: &[Observation],
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Plan> {
    let budget = ScanBudget::new(super::budget::StopToken::new(cancel, None), SCAN);
    plan_bounded(root, returned, &budget)
}

#[cfg(test)]
fn finish(
    root: &Path,
    style: Style,
    today: Day,
    plan: &Plan,
    hits: &BTreeMap<String, Searched>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<VerifiedFact> {
    let budget = ScanBudget::new(super::budget::StopToken::new(cancel, None), SCAN);
    finish_bounded(root, style, today, plan, hits, &budget)
}

/// Whether this event may start a review: the switch and a prose read.
fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_acceptance_criteria
        && returned
            .iter()
            .any(|o| is_prose(&o.path) && safe_path(&o.path))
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
            .task_slot(cx.key, TaskKind::AcceptanceReview, root)
            .filter(|slot| *slot.payload == TaskPayload::AcceptanceReview)?
            .id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        Duration::from_millis(100),
    ) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let observed = returned.to_vec();
    let Ok(Some(plan)) = job
        .blocking(SCAN, {
            let root_path = root_path.clone();
            move |budget| plan_bounded(&root_path, &observed, budget)
        })
        .await
    else {
        return nothing();
    };
    let mut hits: BTreeMap<String, Searched> = BTreeMap::new();
    for query in plan.queries.clone() {
        let Ok(Some(Some(reply))) = job
            .search(Box::pin(proposals::find(
                cx,
                index,
                &query,
                "text",
                SEARCH_LIMIT,
                cutoff,
            )))
            .await
        else {
            return nothing();
        };
        let Some(found) = hits_of(reply, &query, &plan.doc) else {
            return nothing();
        };
        hits.insert(query, found);
    }
    let style = Style {
        wiki: cx.wording.wiki,
        prefix: cx.wording.prefix,
        max_bytes: cx.wording.max_bytes,
    };
    let today = obligations::day_of(cx.now);
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |budget| {
            finish_bounded(&root_path, style, today, &plan, &hits, budget)
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"acceptance-criteria/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("acceptance:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::AcceptanceReview, root)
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

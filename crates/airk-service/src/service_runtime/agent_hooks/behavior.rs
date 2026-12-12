// SPDX-License-Identifier: Apache-2.0
//! Bearing A18. Report literal Rust mode selectors and branch locations from a
//! fingerprinted read. Definitions and observed Compose inputs can add evidence.
//! The hook does not claim an effective runtime value from a source default.
//! A selector needs live Rust and a resolved environment read and error case.

pub(super) mod syntax;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    configuration,
    evidence::{Evidence, ReadLimits},
    generated,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::agent_assist::{
    FileRole,
    hook::{Observation, line_sha256},
    session::{BehaviorScope, TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::{FIND_SCHEMA, FindKind, FindReply, Live, Outcome},
};
use airk_core::identity::{RevisionToken, framed_digest};
use serde_json::{Map, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tokio::time::Instant;

const MAX_FOLLOWUP_FILES: usize = 4;
const MAX_COMPOSE_LINES: usize = 512;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 1 + MAX_FOLLOWUP_FILES,
    file_bytes: 128 * 1024,
    total_bytes: 512 * 1024,
};
const DEFINITION_PAGE: usize = 2;
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 325_000,
    bytes: READ_LIMITS.total_bytes as usize,
};
type ReadLines = BTreeMap<String, BTreeMap<u32, String>>;

struct Candidate {
    path: String,
    content: [u8; 32],
    selector: syntax::Selector,
}

#[derive(Clone)]
struct Location {
    path: String,
    line: u32,
}

struct IndexEvidence {
    revision: Option<String>,
    definitions: BTreeMap<String, Location>,
}

impl IndexEvidence {
    fn empty() -> Self {
        Self {
            revision: None,
            definitions: BTreeMap::new(),
        }
    }

    fn add(&mut self, name: &str, reply: FindReply) -> Option<()> {
        if reply.query != name || reply.revision.parse::<RevisionToken>().is_err() {
            return None;
        }
        if let Some(revision) = &self.revision {
            if *revision != reply.revision {
                return None;
            }
        } else {
            self.revision = Some(reply.revision.clone());
        }
        if let super::search::SearchCompleteness::Complete(page) =
            super::search::classify(&reply, DEFINITION_PAGE)
            && reply.outcome == Outcome::Found
            && reply.kind == Some(FindKind::Definition)
            && reply.results.len() == 1
            && reply.changed.is_empty()
        {
            let found = &page.reply().results[0];
            if found.live == Live::Current
                && found.kind == FindKind::Definition
                && found.role == FileRole::Source
                && found.name.as_deref() == Some(name)
                && rust_path(&found.path)
            {
                let line = u32::try_from(found.line).ok().filter(|line| *line > 0)?;
                self.definitions.insert(
                    name.to_owned(),
                    Location {
                        path: found.path.clone(),
                        line,
                    },
                );
            }
        }
        Some(())
    }
}

fn safe_path(path: &str) -> bool {
    path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn rust_path(path: &str) -> bool {
    path.ends_with(".rs") && safe_path(path)
}

fn compose_path(path: &str) -> bool {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    (leaf.starts_with("compose.") || leaf.starts_with("docker-compose."))
        && (leaf.ends_with(".yaml") || leaf.ends_with(".yml"))
        && safe_path(path)
}

fn eligible(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_profile_conditionals && returned.iter().any(|item| rust_path(&item.path))
}

fn prepare(
    root: &Path,
    scope: &BehaviorScope,
    returned: &[Observation],
    scan: &ScanBudget<'_>,
) -> Option<Candidate> {
    let mut paths = returned.iter().filter(|item| rust_path(&item.path));
    let path = &paths.next()?.path;
    if paths.any(|observation| observation.path != *path) {
        return None;
    }
    scan.charge_matches(returned.len()).ok()?;
    let observations: Vec<_> = returned
        .iter()
        .filter(|item| item.path == *path)
        .cloned()
        .collect();
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let content = files.load(path).ok()??;
    let lines = generated::observed_lines_bounded(&content, &observations, scan)?;
    let mut candidates = Vec::new();
    for selector in scan.iter(syntax::selectors(&content, scan)?) {
        let selector = selector.ok()?;
        if lines
            .range(selector.first..=selector.last_header)
            .next()
            .is_some()
        {
            candidates.push(selector);
        }
    }
    let named = |selector: &syntax::Selector| scope.identifiers.contains(&selector.setting);
    if candidates.iter().any(named) {
        candidates.retain(named);
    } else if scope.identifiers.iter().any(|name| {
        name.contains('_')
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    }) {
        return None;
    }
    if candidates.len() != 1 {
        return None;
    }
    Some(Candidate {
        path: path.clone(),
        content: Sha256::digest(content.as_bytes()).into(),
        selector: candidates.pop()?,
    })
}

async fn index_evidence(
    cx: &Context<'_>,
    index: &str,
    candidate: &Candidate,
    scope: &BehaviorScope,
    deadline: Instant,
) -> IndexEvidence {
    let mut evidence = IndexEvidence::empty();
    let mut seen = BTreeSet::new();
    let branches = &candidate.selector.branches;
    let named = scope
        .value
        .as_ref()
        .is_some_and(|value| branches.iter().any(|branch| branch.value == *value));
    for branch in branches
        .iter()
        .filter(|branch| scope.revision.is_some() || branch.target.lookup)
        .filter(|branch| !named || scope.value.as_ref() == Some(&branch.value))
    {
        let name = &branch.target.name;
        if !seen.insert(name) {
            continue;
        }
        if seen.len() > MAX_FOLLOWUP_FILES || Instant::now() >= deadline {
            break;
        }
        let mut args = Map::new();
        args.insert("query".into(), json!(name));
        args.insert("kind".into(), json!(FindKind::Definition));
        args.insert("limit".into(), json!(DEFINITION_PAGE));
        args.insert("assist_hook".into(), json!(true));
        if let Some(profile) = &cx.profile {
            args.insert("assist_profile".into(), json!(profile));
        }
        let Some(result) = super::read_within(
            cx,
            index,
            "airk_find_code",
            args,
            deadline.saturating_duration_since(Instant::now()),
        )
        .await
        else {
            break;
        };
        let Some(reply) =
            super::tool_reply(&result, FIND_SCHEMA).and_then(super::search::decode_reply)
        else {
            continue;
        };
        if evidence.add(name, reply).is_none() {
            return IndexEvidence::empty();
        }
    }
    evidence
}

/// A Compose input can only corroborate uncertainty here. This case does not
/// bind the selected Rust process to a service in the observed Compose file.
fn unbound_compose(
    files: &mut Evidence<'_>,
    compose: &ReadLines,
    setting: &str,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let mut unbound = false;
    for item in scan.iter(compose) {
        let (path, observed) = item.ok()?;
        let content = files.load(path).ok()??;
        scan.charge_bytes(content.len()).ok()?;
        let possible = configuration::environment_locations(path, &content, setting, scan);
        scan.checkpoint().ok()?;
        let Ok(possible) = possible else {
            continue;
        };
        let possible = scan
            .iter(possible)
            .collect::<Result<BTreeSet<_>, _>>()
            .ok()?;
        if possible.is_empty() {
            continue;
        }
        for line in scan.iter(content.split('\n').enumerate()) {
            let (i, text) = line.ok()?;
            let number = u32::try_from(i + 1).ok()?;
            if let Some(digest) = observed.get(&number)
                && possible.contains(&number)
                && line_sha256(text) == *digest
            {
                unbound = true;
                break;
            }
        }
    }
    Some(unbound)
}

fn finish(
    root: &Path,
    scope: &BehaviorScope,
    candidate: &Candidate,
    mut index: IndexEvidence,
    compose: &ReadLines,
    scan: &ScanBudget<'_>,
    wording: Wording,
) -> Option<VerifiedFact> {
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let content = files.load(&candidate.path).ok()??;
    scan.charge_bytes(content.len()).ok()?;
    let digest: [u8; 32] = Sha256::digest(content.as_bytes()).into();
    if digest != candidate.content {
        return None;
    }
    let mut text = FactText::new(wording.max_bytes);
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    if let Some(requested) = scope.revision.as_deref() {
        // An index revision on a definition result does not prove the revision
        // of a live selector. Until the selector itself can be pinned, state
        // only the requested revision and the limits of the available proof.
        text.literal("Condition: requested revision ")?;
        revision(&mut text, requested)?;
        if let Some(indexed) = index.revision.as_deref() {
            text.literal(" is unverified for the selector against indexed revision ")?;
            revision(&mut text, indexed)?;
        } else {
            text.literal(" could not be verified for the selector")?;
        }
        text.literal(".")?;
        return text.finish(files.verify_cited(root)?);
    }
    if compose.len() > MAX_FOLLOWUP_FILES
        || compose
            .values()
            .any(|lines| lines.len() > MAX_COMPOSE_LINES)
    {
        return None;
    }
    let unbound = unbound_compose(&mut files, compose, &candidate.selector.setting, scan)?;
    let mut remaining = MAX_FOLLOWUP_FILES - compose.len();
    let mut opened = BTreeMap::new();
    let mut verified = BTreeMap::new();
    for item in scan.iter(std::mem::take(&mut index.definitions)) {
        let (name, definition) = item.ok()?;
        let source = if definition.path == candidate.path {
            &content
        } else if let Some(source) = opened.get(&definition.path) {
            source
        } else {
            if remaining == 0 {
                return None;
            }
            remaining -= 1;
            let source = files.load(&definition.path).ok()??;
            opened.entry(definition.path.clone()).or_insert(source)
        };
        if syntax::definition(source, &name, definition.line, scan)? {
            verified.insert(name, definition);
        }
    }
    index.definitions = verified;
    render(&mut text, scope, candidate, &index, unbound, style, scan)?;
    scan.charge_matches(0).ok()?;
    text.finish(files.verify_cited(root)?)
}

fn revision(text: &mut FactText, value: &str) -> Option<()> {
    if value.parse::<RevisionToken>().is_ok() {
        for (i, token) in value.split(':').enumerate() {
            if i > 0 {
                text.literal(":")?;
            }
            text.push(&render_token(TokenKind::Value, token)?)?;
        }
        Some(())
    } else {
        text.push(&render_token(TokenKind::Value, value)?)
    }
}

fn mode(text: &mut FactText, value: &str) -> Option<()> {
    text.literal("\"")?;
    if !value.is_empty() {
        text.push(&render_token(TokenKind::Value, value)?)?;
    }
    text.literal("\"")
}

fn cite(text: &mut FactText, path: &str, line: u32, style: CitationStyle) -> Option<()> {
    text.push(&render_citation(
        path,
        Some(LineAnchor {
            first: line.into(),
            through: None,
            outside: false,
        }),
        style,
    )?)
}

fn render(
    text: &mut FactText,
    scope: &BehaviorScope,
    candidate: &Candidate,
    index: &IndexEvidence,
    unbound_compose: bool,
    style: CitationStyle,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let selector = &candidate.selector;
    let path = &candidate.path;
    text.literal("Rust mode selector (completed read)\nSetting: ")?;
    text.push(&render_token(TokenKind::Identifier, &selector.setting)?)?;
    text.literal(" (")?;
    cite(text, path, selector.setting_line, style)?;
    text.literal(").\n")?;
    text.literal("Source default: ")?;
    let line = if let Some((value, line)) = &selector.default {
        mode(text, value)?;
        *line
    } else {
        text.literal("no literal default")?;
        selector.setting_line
    };
    text.literal(" (")?;
    cite(text, path, line, style)?;
    text.literal(").\n")?;

    let bound = scope.value.as_deref().filter(|value| {
        selector
            .branches
            .iter()
            .any(|branch| branch.value == *value)
    });
    if let Some(value) = bound {
        text.literal("Requested value: ")?;
        mode(text, value)?;
        text.literal(".\n")?;
    }
    for branch in scan.iter(&selector.branches) {
        let branch = branch.ok()?;
        mode(text, &branch.value)?;
        text.literal(" => ")?;
        cite(text, path, branch.target.line, style)?;
        if branch.target.lookup
            && (bound.is_none() || bound == Some(branch.value.as_str()))
            && let Some(definition) = index.definitions.get(&branch.target.name)
        {
            text.literal(" (indexed declaration ")?;
            cite(text, &definition.path, definition.line, style)?;
            text.literal(")")?;
        }
        text.literal(".\n")?;
    }
    text.literal("Unknown value => error at ")?;
    cite(text, path, selector.unknown_line, style)?;
    text.literal(".\n")?;
    if scope.value.is_some() && bound.is_none() {
        text.literal("Condition: the requested value could not be bound to a verified branch.\n")?;
    } else if bound.is_none() {
        text.literal("Condition: no value was named; select a branch only when the effective value is known.\n")?;
    }
    if unbound_compose {
        text.literal("Unresolved source: Compose service for this process is unverified.\n")?;
    }
    text.literal("Condition: the effective launch, process environment and deployment overrides are unverified.")?;
    if selector.default.is_some() {
        text.literal(" The source default applies when the selector reads no value.")?;
    }
    Some(())
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    if !eligible(cx.s, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (scope, slot_id, compose) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::ProfileConditionals, root)?;
        let TaskPayload::ProfileConditionals(scope) = slot.payload else {
            return None;
        };
        let compose = hooks.sessions.matching_observations(
            cx.key,
            root,
            compose_path,
            MAX_FOLLOWUP_FILES + 1,
            MAX_COMPOSE_LINES + 1,
        );
        (scope.clone(), slot.id, compose)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let mut job =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE).ok()?;
    let cutoff = job.deadline();
    let worktree = Path::new(root).to_owned();
    let read_root = worktree.clone();
    let read_scope = scope.clone();
    let returned = returned.to_vec();
    let candidate = job
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(&read_root, &read_scope, &returned, scan)
        })
        .await
        .ok()??;

    let now = Instant::now();
    let index_deadline = now + cutoff.saturating_duration_since(now) / 2;
    let evidence = job
        .search(Box::pin(index_evidence(
            cx,
            index,
            &candidate,
            &scope,
            index_deadline,
        )))
        .await
        .ok()?;
    let wording = cx.wording;
    let fact = job
        .blocking(SCAN_LIMITS, move |scan| {
            finish(
                &worktree, &scope, &candidate, evidence, &compose, scan, wording,
            )
        })
        .await
        .ok()??;
    let digest = framed_digest(
        b"mode-conditional/1",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("behavior:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::ProfileConditionals, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

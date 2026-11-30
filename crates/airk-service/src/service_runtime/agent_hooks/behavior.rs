// SPDX-License-Identifier: Apache-2.0
//! Bearing A18. Report literal Rust mode selectors and branch locations from a
//! fingerprinted read. Definitions and observed Compose inputs can add evidence.
//! The hook does not claim an effective runtime value from a source default.

pub(super) mod syntax;
#[cfg(test)]
mod tests;

use super::{Context, HookReason, HookReply, admit_legacy_after_read, configuration, generated};
use airk_core::agent_assist::{
    hook::{Observation, line_sha256},
    session::BehaviorScope,
    settings::AssistSettings,
    tools::{FIND_SCHEMA, FindKind, FindReply, Live},
};
use airk_core::identity::{RevisionToken, framed_digest};
use serde_json::{Map, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use tokio::time::Instant;

const MAX_READ_PATHS: usize = 4;
const MAX_FOLLOWUP_FILES: usize = 4;
const MAX_COMPOSE_LINES: usize = 512;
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
        if reply.revision.parse::<RevisionToken>().is_err() {
            return None;
        }
        if let Some(revision) = &self.revision {
            if *revision != reply.revision {
                return None;
            }
        } else {
            self.revision = Some(reply.revision);
        }
        if reply.query == name
            && reply.total == 1
            && reply.results.len() == 1
            && reply.limit_reached.is_none()
            && reply.dropped == 0
        {
            let found = &reply.results[0];
            if found.live == Live::Current
                && found.kind == FindKind::Definition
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
    cancel: &AtomicBool,
) -> Option<Candidate> {
    let mut observations: BTreeMap<&str, Vec<Observation>> = BTreeMap::new();
    for item in returned.iter().filter(|item| rust_path(&item.path)) {
        observations
            .entry(&item.path)
            .or_default()
            .push(item.clone());
        if observations.len() > MAX_READ_PATHS {
            return None;
        }
    }

    let mut files = configuration::Files::open(root, cancel).ok()?;
    let mut candidates = Vec::new();
    for (path, observed) in observations {
        let content = files.load(path).ok()??;
        let lines = generated::observed_lines(&content, &observed)?;
        for selector in syntax::selectors(&content, cancel)? {
            if lines
                .range(selector.first..=selector.last_header)
                .next()
                .is_none()
            {
                continue;
            }
            candidates.push(Candidate {
                path: path.to_owned(),
                content: Sha256::digest(content.as_bytes()).into(),
                selector,
            });
        }
    }
    let named = |candidate: &Candidate| scope.identifiers.contains(&candidate.selector.setting);
    if candidates.iter().any(named) {
        candidates.retain(named);
    } else if scope.identifiers.iter().any(|name| {
        name.contains('_')
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    }) {
        // The prompt names a setting that this read did not establish.
        return None;
    } else if let Some(value) = &scope.value {
        // A named value can distinguish two otherwise unrelated selectors.
        let count = candidates
            .iter()
            .filter(|candidate| {
                candidate
                    .selector
                    .branches
                    .iter()
                    .any(|branch| branch.value == *value)
            })
            .count();
        if count == 1 {
            candidates.retain(|candidate| {
                candidate
                    .selector
                    .branches
                    .iter()
                    .any(|branch| branch.value == *value)
            });
        }
    }
    if candidates.len() != 1 || files.verified_worktree(root).is_none() {
        return None;
    }
    candidates.pop()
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
        args.insert("limit".into(), json!(2));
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
        let Some(reply) = super::tool_reply(&result, FIND_SCHEMA)
            .and_then(|value| serde_json::from_value(value).ok())
        else {
            continue;
        };
        if evidence.add(name, reply).is_none() {
            return IndexEvidence::empty();
        }
    }
    evidence
}

#[derive(Default)]
struct Sources {
    assignments: Vec<Location>,
    blockers: BTreeSet<&'static str>,
}

struct Prepared {
    worktree: PathBuf,
    text: String,
}

fn finish(
    root: &Path,
    scope: &BehaviorScope,
    candidate: &Candidate,
    mut index: IndexEvidence,
    compose: &ReadLines,
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let mut files = configuration::Files::open(root, cancel).ok()?;
    let text = files.load(&candidate.path).ok()??;
    let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
    if digest != candidate.content {
        return None;
    }
    if let Some(revision) = &scope.revision
        && index.revision.as_ref() != Some(revision)
    {
        let text = match index.revision {
            Some(indexed) => format!(
                "Condition: requested revision {revision} is unverified against indexed revision {indexed}."
            ),
            None => format!(
                "Condition: requested revision {revision} could not be verified against the index."
            ),
        };
        return Some(Prepared {
            worktree: files.verified_worktree(root)?,
            text,
        });
    }

    let mut sources = Sources::default();
    let mut followups = 0;
    for (path, observed) in compose {
        if followups == MAX_FOLLOWUP_FILES {
            break;
        }
        followups += 1;
        let Ok(Some(content)) = files.load(path) else {
            continue;
        };
        match configuration::environment_locations(path, &content, &candidate.selector.setting) {
            Ok(lines) => {
                for line in lines {
                    if let Some(digest) = observed.get(&line)
                        && content
                            .split('\n')
                            .nth((line - 1) as usize)
                            .is_some_and(|value| line_sha256(value) == *digest)
                    {
                        sources.assignments.push(Location {
                            path: path.clone(),
                            line,
                        });
                        if sources.assignments.len() == MAX_FOLLOWUP_FILES {
                            break;
                        }
                    }
                }
            }
            Err(blocker) => {
                // A parser refusal adds a blocker if at least one line is from the completed read.
                if content.split('\n').enumerate().any(|(i, text)| {
                    observed
                        .get(&(i as u32 + 1))
                        .is_some_and(|digest| line_sha256(text) == *digest)
                }) {
                    sources.blockers.insert(blocker);
                }
            }
        }
    }
    let mut opened = BTreeMap::new();
    index.definitions.retain(|name, definition| {
        let content = if definition.path == candidate.path {
            Some(&text)
        } else if let Some(content) = opened.get(&definition.path) {
            Some(content)
        } else if followups < MAX_FOLLOWUP_FILES {
            followups += 1;
            files
                .load(&definition.path)
                .ok()
                .flatten()
                .map(|content| &*opened.entry(definition.path.clone()).or_insert(content))
        } else {
            None
        };
        content.is_some_and(|content| syntax::definition(content, name, definition.line, cancel))
    });
    let text = render(scope, candidate, &index, &sources)?;
    Some(Prepared {
        worktree: files.verified_worktree(root)?,
        text,
    })
}

fn render(
    scope: &BehaviorScope,
    candidate: &Candidate,
    index: &IndexEvidence,
    sources: &Sources,
) -> Option<String> {
    let selector = &candidate.selector;
    let path = &candidate.path;
    let mut text = format!(
        "Rust mode selector (completed read)\nSetting: {} ({}:{}).\n",
        selector.setting, path, selector.setting_line
    );
    if let Some(revision) = &index.revision {
        writeln!(text, "Indexed revision: {revision}.").ok()?;
    }
    if let Some((value, line)) = &selector.default {
        writeln!(text, "Source default: {value:?} ({path}:{line}).").ok()?;
    } else {
        writeln!(
            text,
            "Source default: no literal default ({path}:{}).",
            selector.setting_line
        )
        .ok()?;
    }

    let bound = scope.value.as_ref().is_some_and(|requested| {
        selector
            .branches
            .iter()
            .any(|branch| branch.value == *requested)
    });
    if bound {
        writeln!(text, "Requested value: {:?}.", scope.value.as_ref()?).ok()?;
    }
    for branch in &selector.branches {
        if bound && scope.value.as_ref() != Some(&branch.value) {
            writeln!(text, "{:?} => {path}:{}.", branch.value, branch.target.line).ok()?;
            continue;
        }
        write!(text, "{:?} => {path}:{}", branch.value, branch.target.line).ok()?;
        if let Some(definition) = index.definitions.get(&branch.target.name) {
            write!(
                text,
                " (definition {}:{})",
                definition.path, definition.line
            )
            .ok()?;
        }
        writeln!(text, ".").ok()?;
    }
    writeln!(
        text,
        "Unknown value => error at {path}:{}.",
        selector.unknown_line
    )
    .ok()?;

    if scope.value.is_some() && !bound {
        writeln!(
            text,
            "Condition: requested value has no accepted branch in the completed read."
        )
        .ok()?;
    } else if !bound {
        writeln!(
            text,
            "Condition: no value was named; select a branch only when the effective value is known."
        )
        .ok()?;
    }
    for assignment in sources.assignments.iter().take(MAX_FOLLOWUP_FILES) {
        writeln!(
            text,
            "Possible override: Compose environment at {}:{}.",
            assignment.path, assignment.line
        )
        .ok()?;
    }
    for blocker in &sources.blockers {
        writeln!(text, "Unresolved source: {blocker}.").ok()?;
    }
    write!(text, "Condition: the effective launch, process environment and deployment overrides are unverified.").ok()?;
    if selector.default.is_some() {
        write!(
            text,
            " The source default applies when the selector reads no value."
        )
        .ok()?;
    }
    Some(text)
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
    let (scope, compose) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let scope = hooks
            .sessions
            .profile_conditional_scope(cx.key, root)?
            .clone();
        let compose = hooks.sessions.matching_observations(
            cx.key,
            root,
            compose_path,
            MAX_FOLLOWUP_FILES,
            MAX_COMPOSE_LINES,
        );
        (scope, compose)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let session = format!("{:?}", cx.key);
    let worktree = Path::new(root).to_owned();
    let read_root = worktree.clone();
    let read_scope = scope.clone();
    let returned = returned.to_vec();
    let candidate = match generated::run(&gate, session.clone(), deadline, move |cancel| {
        prepare(&read_root, &read_scope, &returned, cancel)
    })
    .await
    {
        generated::Run::Done(Some(candidate)) => candidate,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    // Optional definition lookups may spend half of the remaining after-tool
    // window. Keep the other half for source revalidation and admission.
    let now = Instant::now();
    let index_deadline = now + deadline.saturating_duration_since(now) / 2;
    let evidence = index_evidence(cx, index, &candidate, &scope, index_deadline).await;
    let finish_scope = scope.clone();
    let prepared = match generated::run(&gate, session, deadline, move |cancel| {
        finish(
            &worktree,
            &finish_scope,
            &candidate,
            evidence,
            &compose,
            cancel,
        )
    })
    .await
    {
        generated::Run::Done(Some(prepared)) => prepared,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let digest = framed_digest(
        b"mode-conditional/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    Some(Ok(admit_legacy_after_read(
        cx,
        &format!("behavior:{digest}"),
        prepared.text,
        deadline,
        |sessions| sessions.profile_conditional_scope(cx.key, root) == Some(&scope),
    )))
}

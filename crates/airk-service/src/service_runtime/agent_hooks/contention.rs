// SPDX-License-Identifier: Apache-2.0
//! Bearing A26. A contended-write repair gets a fact only when a completed Rust
//! read identifies the write, its SQL key and transaction owner agree with a
//! protected sibling, and a local test exercises concurrent writes.

mod evidence;
mod rust;
mod sql;
#[cfg(test)]
mod tests;

use super::{Context, HookReason, HookReply, admit_legacy_after_read, configuration::Files, generated};
use airk_core::{
    SearchResponse,
    agent_assist::{hook::Observation, settings::AssistSettings},
    identity::framed_digest,
    service::ControlResponse,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use tokio::time::Instant;

const MAX_FILES: usize = 6;

fn rust_path(path: &str) -> bool {
    path.len() <= 512
        && path.ends_with(".rs")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn crate_prefix(path: &str) -> Option<&str> {
    path.rsplit_once("/src/")
        .map(|(root, _)| root)
        .or_else(|| path.starts_with("src/").then_some(""))
}

fn under(prefix: &str, folder: &str) -> String {
    if prefix.is_empty() {
        format!("{folder}/")
    } else {
        format!("{prefix}/{folder}/")
    }
}

fn eligible(settings: &AssistSettings, observed: &[Observation]) -> bool {
    settings.fact_contention_siblings && observed.iter().any(|item| rust_path(&item.path))
}

struct Candidate {
    path: String,
    root: String,
    content: [u8; 32],
    observed: BTreeSet<u32>,
    writer: evidence::Writer,
}

fn prepare(root: &Path, returned: &[Observation], cancel: &AtomicBool) -> Option<Candidate> {
    let mut paths = returned.iter().filter(|item| rust_path(&item.path));
    let first = paths.next()?;
    if paths.any(|observation| observation.path != first.path) {
        return None;
    }
    let crate_root = crate_prefix(&first.path)?;
    let mut files = Files::open(root, cancel).ok()?;
    let text = files.load(&first.path).ok()??;
    let observed = generated::observed_lines(
        &text,
        &returned
            .iter()
            .filter(|item| item.path == first.path)
            .cloned()
            .collect::<Vec<_>>(),
    )?;
    let source = rust::Source::parse(&text, cancel)?;
    let (writer, _) = evidence::target(&source, &observed)?;
    files.verified_worktree(root)?;
    Some(Candidate {
        path: first.path.clone(),
        root: crate_root.to_owned(),
        content: Sha256::digest(text.as_bytes()).into(),
        observed,
        writer,
    })
}

fn search_reply(response: &ControlResponse) -> Option<SearchResponse> {
    fn find(value: &Value) -> Option<SearchResponse> {
        if value.get("hits").is_some() && value.get("collection").is_some() {
            return serde_json::from_value(value.clone()).ok();
        }
        match value {
            Value::Object(map) => map.values().find_map(find),
            Value::Array(values) => values.iter().find_map(find),
            _ => None,
        }
    }
    let ControlResponse::ToolResult { result } = response else {
        return None;
    };
    if result["isError"].as_bool() == Some(true) {
        return None;
    }
    if let Some(value) = result.get("structuredContent")
        && let Some(reply) = find(value)
    {
        return Some(reply);
    }
    let text = result["content"]
        .as_array()?
        .iter()
        .find_map(|part| part["text"].as_str())?;
    find(&serde_json::from_str(text).ok()?)
}

async fn indexed_paths(
    cx: &Context<'_>,
    index: &str,
    query: &str,
    prefix: &str,
    deadline: Instant,
) -> Vec<String> {
    let timeout = deadline.saturating_duration_since(Instant::now());
    if timeout.is_zero() {
        return Vec::new();
    }
    let Some(args) = json!({
        "query": query, "mode": "lexical", "path_prefix": prefix, "limit": 12,
        "max_bytes": 4096, "language": "rust"
    })
    .as_object()
    .cloned() else {
        return Vec::new();
    };
    let Some(reply) = super::read_within(cx, index, "airk_search", args, timeout)
        .await
        .as_ref()
        .and_then(search_reply)
    else {
        return Vec::new();
    };
    reply
        .hits
        .into_iter()
        .map(|hit| hit.citation.path)
        .filter(|path| path.starts_with(prefix) && rust_path(path))
        .collect()
}

async fn discover(
    cx: &Context<'_>,
    index: &str,
    candidate: &Candidate,
    deadline: Instant,
) -> Vec<String> {
    let src = under(&candidate.root, "src");
    let tests = under(&candidate.root, "tests");
    let Some(name) = candidate.writer.aliases.first() else {
        return Vec::new();
    };
    let table = candidate
        .writer
        .table
        .rsplit('.')
        .next()
        .unwrap_or(&candidate.writer.table);
    let neighbor = candidate
        .path
        .rsplit_once('/')
        .map_or(src.as_str(), |(dir, _)| dir);
    let lookups = [
        (name.as_str(), tests.as_str(), 2),
        (name.as_str(), src.as_str(), 1),
        (table, src.as_str(), 1),
        ("pg_advisory_xact_lock", neighbor, 1),
    ];
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    seen.insert(candidate.path.clone());
    for (query, prefix, cap) in lookups {
        let before = paths.len();
        // Reserve a share of the deadline for each remaining lookup.
        let now = Instant::now();
        let step = now + deadline.saturating_duration_since(now) / 2;
        for path in indexed_paths(cx, index, query, prefix, step).await {
            if seen.insert(path.clone()) {
                paths.push(path);
            }
            if paths.len() >= MAX_FILES - 1 {
                return paths;
            }
            if paths.len() - before == cap {
                break;
            }
        }
    }
    paths
}

struct Prepared {
    worktree: PathBuf,
    text: String,
}

fn finish(
    root: &Path,
    candidate: &Candidate,
    paths: &[String],
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let mut files = Files::open(root, cancel).ok()?;
    let text = files.load(&candidate.path).ok()??;
    let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
    if digest != candidate.content {
        return None;
    }
    let source = rust::Source::parse(&text, cancel)?;
    let (target, siblings) = evidence::target(&source, &candidate.observed)?;
    let mut siblings = siblings
        .into_iter()
        .map(|writer| (candidate.path.clone(), writer))
        .collect::<Vec<_>>();
    let mut witness =
        evidence::witness(&source, &target).map(|item| (candidate.path.clone(), item));

    let allowed_src = under(&candidate.root, "src");
    let allowed_tests = under(&candidate.root, "tests");
    let mut seen = BTreeSet::from([&candidate.path]);
    for path in paths {
        if seen.len() == MAX_FILES {
            break;
        }
        if !rust_path(path)
            || !(path.starts_with(&allowed_src) || path.starts_with(&allowed_tests))
            || !seen.insert(path)
        {
            continue;
        }
        let Ok(Some(text)) = files.load(path) else {
            continue;
        };
        let Some(source) = rust::Source::parse(&text, cancel) else {
            continue;
        };
        if witness.is_none() {
            witness = evidence::witness(&source, &target).map(|item| (path.clone(), item));
        }
        if path.starts_with(&allowed_src) {
            siblings.extend(
                evidence::writers(&source)
                    .into_iter()
                    .map(|writer| (path.clone(), writer)),
            );
        }
    }
    let (path, witness) = witness?;
    let text = evidence::render(&target, &candidate.path, &siblings, (&path, &witness))?;
    Some(Prepared {
        worktree: files.verified_worktree(root)?,
        text,
    })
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
    {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !hooks.sessions.has_contention_scope(cx.key, root)
        {
            return None;
        }
    }
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let session = format!("{:?}", cx.key);
    let worktree = Path::new(root).to_owned();
    let read_root = worktree.clone();
    let returned = returned.to_vec();
    let candidate = match generated::run(&gate, session.clone(), deadline, move |cancel| {
        prepare(&read_root, &returned, cancel)
    })
    .await
    {
        generated::Run::Done(Some(candidate)) => candidate,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let now = Instant::now();
    let index_deadline = now + deadline.saturating_duration_since(now) / 2;
    let paths = discover(cx, index, &candidate, index_deadline).await;
    let prepared = match generated::run(&gate, session, deadline, move |cancel| {
        finish(&worktree, &candidate, &paths, cancel)
    })
    .await
    {
        generated::Run::Done(Some(prepared)) => prepared,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let digest = framed_digest(
        b"contention-sibling/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    Some(Ok(admit_legacy_after_read(
        cx,
        &format!("contention:{digest}"),
        prepared.text,
        deadline,
        |sessions| sessions.has_contention_scope(cx.key, root),
    )))
}

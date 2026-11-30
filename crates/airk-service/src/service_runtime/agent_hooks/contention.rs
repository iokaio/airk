// SPDX-License-Identifier: Apache-2.0
//! Bearing A26. A contended-write repair gets a fact only when a completed Rust
//! read identifies the write, its SQL key and transaction owner agree with a
//! protected sibling, and a local test exercises concurrent writes.

mod evidence;
mod rust;
mod sql;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{CitationStyle, VerifiedFact},
};
use airk_core::{
    SearchResponse,
    agent_assist::{hook::Observation, session::TaskKind, settings::AssistSettings},
    identity::framed_digest,
    service::ControlResponse,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path};
use tokio::time::Instant;

const MAX_FILES: usize = 6;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: MAX_FILES,
    file_bytes: 128 * 1024,
    total_bytes: 512 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 750_000,
    bytes: READ_LIMITS.total_bytes as usize,
};

fn rust_path(path: &str) -> bool {
    path.len() <= 512
        && path.ends_with(".rs")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

// Use a real package boundary. A module directory called "src" is not a crate.
fn crate_scope(
    path: &str,
    files: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
) -> Option<(String, usize)> {
    let roots = path
        .rmatch_indices("/src/")
        .map(|(at, _)| &path[..at])
        .chain(path.starts_with("src/").then_some(""));
    for (probe, root) in scan.iter(roots).enumerate() {
        // Preserve room for the observed writer and at least one witness read.
        if probe >= MAX_FILES - 2 {
            return None;
        }
        let root = root.ok()?;
        let manifest = if root.is_empty() {
            "Cargo.toml".to_owned()
        } else {
            format!("{root}/Cargo.toml")
        };
        if let Some(text) = files.load(&manifest).ok()? {
            scan.charge_bytes(text.len()).ok()?;
            let manifest = text.parse::<toml::Table>().ok()?;
            let package = manifest.get("package")?.get("name")?.as_str()?;
            return (!package.is_empty()).then(|| (root.to_owned(), MAX_FILES - probe - 2));
        }
    }
    None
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
    followups: usize,
    content: [u8; 32],
    observed: BTreeSet<u32>,
    writer: evidence::Writer,
}

fn prepare(root: &Path, returned: &[Observation], scan: &ScanBudget<'_>) -> Option<Candidate> {
    let mut paths = returned.iter().filter(|item| rust_path(&item.path));
    let first = paths.next()?;
    if paths.any(|observation| observation.path != first.path) {
        return None;
    }
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let (crate_root, followups) = crate_scope(&first.path, &mut files, scan)?;
    let text = files.load(&first.path).ok()??;
    scan.charge_bytes(text.len()).ok()?;
    let observed = generated::observed_lines(
        &text,
        &returned
            .iter()
            .filter(|item| item.path == first.path)
            .cloned()
            .collect::<Vec<_>>(),
    )?;
    let source = rust::Source::parse(&text, scan)?;
    let (writer, _) = evidence::target(&source, &observed, scan)?;
    Some(Candidate {
        path: first.path.clone(),
        root: crate_root,
        followups,
        content: Sha256::digest(text.as_bytes()).into(),
        observed,
        writer,
    })
}

pub(super) fn search_reply(response: &ControlResponse) -> Option<SearchResponse> {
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
            if paths.len() >= candidate.followups {
                return paths;
            }
            if paths.len() - before == cap {
                break;
            }
        }
    }
    paths
}

fn finish(
    root: &Path,
    candidate: &Candidate,
    paths: &[String],
    scan: &ScanBudget<'_>,
    style: CitationStyle,
    max_bytes: usize,
) -> Option<VerifiedFact> {
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let (crate_root, followups) = crate_scope(&candidate.path, &mut files, scan)?;
    if crate_root != candidate.root || followups != candidate.followups || paths.len() > followups {
        return None;
    }
    let text = files.load(&candidate.path).ok()??;
    scan.charge_bytes(text.len()).ok()?;
    let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
    if digest != candidate.content {
        return None;
    }
    let source = rust::Source::parse(&text, scan)?;
    let (target, siblings) = evidence::target(&source, &candidate.observed, scan)?;
    let mut siblings = siblings
        .into_iter()
        .map(|writer| (candidate.path.clone(), writer))
        .collect::<Vec<_>>();
    let mut witness =
        evidence::witness(&source, &target, scan)?.map(|item| (candidate.path.clone(), item));

    let allowed_src = under(&candidate.root, "src");
    let allowed_tests = under(&candidate.root, "tests");
    let mut seen = BTreeSet::from([&candidate.path]);
    for path in scan.iter(paths) {
        let path = path.ok()?;
        let suffix = path
            .strip_prefix(&allowed_src)
            .or_else(|| path.strip_prefix(&allowed_tests));
        if !rust_path(path)
            || suffix.is_none_or(|tail| tail.starts_with("src/") || tail.contains("/src/"))
            || !seen.insert(path)
        {
            continue;
        }
        let text = files.load(path).ok()??;
        scan.charge_bytes(text.len()).ok()?;
        let source = rust::Source::parse(&text, scan)?;
        if witness.is_none() {
            witness = evidence::witness(&source, &target, scan)?.map(|item| (path.clone(), item));
        }
        if path.starts_with(&allowed_src) {
            siblings.extend(
                evidence::writers(&source, scan)?
                    .into_iter()
                    .map(|writer| (path.clone(), writer)),
            );
        }
    }
    let (path, witness) = witness?;
    let fact = evidence::render(
        &target,
        &candidate.path,
        &siblings,
        (&path, &witness),
        style,
        max_bytes,
        scan,
    )?;
    fact.finish(files.verify_cited(root)?)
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
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        hooks
            .sessions
            .task_slot(cx.key, TaskKind::Contention, root)?
            .id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let mut job =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE).ok()?;
    let cutoff = job.deadline();
    let worktree = Path::new(root).to_owned();
    let read_root = worktree.clone();
    let returned = returned.to_vec();
    let candidate = job
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(&read_root, &returned, scan)
        })
        .await
        .ok()??;
    let now = Instant::now();
    let index_deadline = now + cutoff.saturating_duration_since(now) / 2;
    let paths = job
        .search(Box::pin(discover(cx, index, &candidate, index_deadline)))
        .await
        .ok()?;
    let style = if cx.wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    let max_bytes = cx.wording.max_bytes;
    let prepared = job
        .blocking(SCAN_LIMITS, move |scan| {
            finish(&worktree, &candidate, &paths, scan, style, max_bytes)
        })
        .await
        .ok()??;
    let digest = framed_digest(
        b"contention-sibling/1",
        &[
            index.as_bytes(),
            prepared.root().as_os_str().as_encoded_bytes(),
            prepared.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("contention:{digest}"),
        prepared,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::Contention, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

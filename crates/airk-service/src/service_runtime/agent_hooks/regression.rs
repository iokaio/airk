// SPDX-License-Identifier: Apache-2.0
//! N1: revision-bound caller evidence. An index hit only nominates a path.

mod syntax;

use super::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated, open_call, open_reads,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
    revision_history::{ReviewRange, VerifiedCommitId, resolution_deadline},
};
use airk_core::agent_assist::{
    hook::Observation,
    session::{SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
    valid_history_path,
};
use airk_core::{identity::framed_digest, service::ControlResponse};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};
use syntax::{Change, Code};
use tokio::time::Instant;

const MAX_FILES: usize = 8;
const MAX_CALLERS: usize = 6;
const MAX_REFERENCES: usize = 24;
const MAX_REFERENCE_REPLY: usize = 64 * 1024;
const MAX_FILE_BYTES: u64 = 128 * 1024;
/// Anchor base, anchor head, and each unchanged caller are read again as live spans.
const LIVE_PARSES: usize = 2 + MAX_FILES - 3;
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: (2 * MAX_FILES + 2 * LIVE_PARSES) * 32_768,
    bytes: (3 * MAX_FILES + LIVE_PARSES) * MAX_FILE_BYTES as usize + MAX_REFERENCE_REPLY,
};

#[derive(Clone)]
struct Review(String, String);

impl Review {
    fn selectors(&self) -> (&str, &str) {
        (&self.0, &self.1)
    }
}

fn request_for(
    enabled: bool,
    sessions: &Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, Review)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::ReviewChange, root)?;
    let TaskPayload::ReviewChange { base, head } = slot.payload else {
        return None;
    };
    Some((slot.id, Review(base.clone(), head.clone())))
}

fn module(path: &str) -> Option<(&str, &str)> {
    if !valid_history_path(path) {
        return None;
    }
    let (package, source) = if let Some(relative) = path.strip_prefix("src/") {
        ("", relative)
    } else {
        path.rsplit_once("/src/")?
    };
    let name = source.strip_suffix(".rs")?;
    (syntax::identifier(name) && !matches!(name, "lib" | "main" | "mod")).then_some((package, name))
}

fn eligible(path: &str) -> bool {
    module(path).is_some()
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Site {
    path: String,
    line: u32,
}

fn references(response: &ControlResponse, scan: &ScanBudget<'_>) -> Option<Vec<Site>> {
    let ControlResponse::ToolResult { result } = response else {
        return None;
    };
    if result["isError"].as_bool() == Some(true) {
        return None;
    }
    let text = result["content"]
        .as_array()?
        .first()?
        .get("text")?
        .as_str()?;
    if text.len() > MAX_REFERENCE_REPLY {
        return None;
    }
    scan.charge_bytes(text.len()).ok()?;
    let body: Value = serde_json::from_str(text).ok()?;
    let hits = body["evidence"]["hits"].as_array()?;
    if hits.len() >= MAX_REFERENCES {
        return None;
    }
    let mut sites = Vec::new();
    for hit in scan.iter(hits) {
        let cite = &hit.ok()?["citation"];
        let path = cite["path"].as_str()?;
        let line = u32::try_from(cite["start_line"].as_u64()?).ok()?;
        if eligible(path) && line != 0 && cite["end_line"].as_u64()? == u64::from(line) {
            sites.push(Site {
                path: path.to_owned(),
                line,
            });
        }
    }
    Some(sites)
}

fn read_pair(
    range: &mut ReviewRange<'_>,
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    path: &str,
) -> Option<(String, String)> {
    let (base, head) = range.blobs(path)?;
    if base.len().max(head.len()) > MAX_FILE_BYTES as usize {
        return None;
    }
    let live = evidence.load(path).ok()??;
    scan.charge_bytes(base.len() + head.len() + live.len())
        .ok()?;
    (live.as_bytes() == head).then_some(())?;
    Some((String::from_utf8(base).ok()?, live))
}

/// Accept only unconditional, direct module declarations in an unchanged
/// conventional Cargo library. Filesystem layout alone cannot bind a caller.
fn modules(
    range: &mut ReviewRange<'_>,
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    package: &str,
) -> Option<BTreeSet<String>> {
    let relative = |path: &str| {
        if package.is_empty() {
            path.to_owned()
        } else {
            format!("{package}/{path}")
        }
    };
    let (base, head) = read_pair(range, evidence, scan, &relative("Cargo.toml"))?;
    if base != head {
        return None;
    }
    let manifest: toml::Table = toml::from_str(&head).ok()?;
    let package_table = manifest.get("package")?.as_table()?;
    if package_table.get("autolib").and_then(toml::Value::as_bool) == Some(false) {
        return None;
    }
    if let Some(lib) = manifest.get("lib") {
        let lib = lib.as_table()?;
        if lib
            .get("path")
            .is_some_and(|path| path.as_str() != Some("src/lib.rs"))
            || lib.get("proc-macro").and_then(toml::Value::as_bool) == Some(true)
        {
            return None;
        }
    }
    let (base, head) = read_pair(range, evidence, scan, &relative("src/lib.rs"))?;
    if base != head {
        return None;
    }
    let mut declared = BTreeSet::new();
    for line in scan.iter(head.lines()) {
        let line = line.ok()?.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let declaration = line.strip_prefix("pub ").unwrap_or(line);
        let name = declaration.strip_prefix("mod ")?.strip_suffix(';')?.trim();
        if !syntax::identifier(name) || !declared.insert(name.to_owned()) {
            return None;
        }
    }
    Some(declared)
}

fn text_for(
    change: &Change<'_>,
    path: &str,
    callers: &[&Site],
    commits: &[(VerifiedCommitId, String); 2],
    wording: Wording,
) -> Option<FactText> {
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let at = |path: &str, first: u32, through: Option<u32>| {
        render_citation(
            path,
            Some(LineAnchor {
                first: first.into(),
                through: through.map(u64::from),
                outside: true,
            }),
            style,
        )
    };
    let mut out = FactText::new(wording.max_bytes);
    out.literal("Caller review evidence")?;
    for (i, label) in ["\nBase ", "\nHead "].into_iter().enumerate() {
        let (start, end) = change.spans[i];
        out.literal(label)?;
        let (proof, id) = &commits[i];
        out.push(&render_token(TokenKind::GitCommit(*proof), id)?)?;
        out.literal(": ")?;
        out.push(&at(path, start, Some(end))?)?;
        out.literal(". Changed ")?;
        out.literal(change.kind)?;
        out.literal(" at ")?;
        out.push(&at(path, change.sites[i], None)?)?;
        out.literal(".")?;
    }
    for caller in callers {
        out.literal("\n- Unchanged direct caller at ")?;
        out.push(&at(&caller.path, caller.line, None)?)?;
        out.literal(".")?;
    }
    out.literal(
        "\nThese callers were verified from bounded index results. The list is not exhaustive.",
    )?;
    out.literal("\nThe behavior difference must be established by running or reasoning about the caller. Bearing did not observe it.")?;
    Some(out)
}

fn prepare(
    root: &Path,
    review: &Review,
    anchor: &Observation,
    scan: &ScanBudget<'_>,
    cutoff: Instant,
    wording: Wording,
    lookup: impl FnOnce(&str) -> Option<Vec<Site>>,
) -> Option<VerifiedFact> {
    let (package, module_name) = module(&anchor.path)?;
    let mut range = ReviewRange::open(root, review.selectors(), scan.token().flag(), cutoff)?;
    let mut evidence = Evidence::open(
        root,
        scan.token(),
        ReadLimits {
            files: MAX_FILES,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: MAX_FILES as u64 * MAX_FILE_BYTES,
        },
    )
    .ok()?;
    let declared = modules(&mut range, &mut evidence, scan, package)?;
    if !declared.contains(module_name) {
        return None;
    }
    let (base, head) = read_pair(&mut range, &mut evidence, scan, &anchor.path)?;
    if base == head {
        return None;
    }
    let seen = generated::observed_lines(&head, std::slice::from_ref(anchor))?;
    let base_code = Code::parse(module_name, &base, scan)?;
    let head_code = Code::parse(module_name, &head, scan)?;
    let change = head_code.change_from(&base_code, &seen, scan)?;
    scan.token().checkpoint().ok()?;
    let mut sites = lookup(change.name)?;
    scan.token().checkpoint().ok()?;
    if sites.len() >= MAX_REFERENCES {
        return None;
    }
    sites.retain(|site| {
        site.path != anchor.path
            && module(&site.path)
                .is_some_and(|(owner, name)| owner == package && declared.contains(name))
    });
    sites.sort();
    sites.dedup();
    let files: BTreeSet<_> = sites.iter().map(|site| site.path.as_str()).collect();
    // Cargo.toml, the crate root, and the observed file also count.
    if files.len() + 3 > MAX_FILES {
        return None;
    }
    let mut callers = Vec::new();
    for path in scan.iter(files) {
        let path = path.ok()?;
        let (old, live) = read_pair(&mut range, &mut evidence, scan, path)?;
        if old != live {
            continue;
        }
        let (_, caller_module) = module(path)?;
        let code = Code::parse(caller_module, &live, scan)?;
        for site in scan.iter(sites.iter().filter(|site| site.path == path)) {
            let site = site.ok()?;
            if code.calls(&change, site.line, scan)? {
                if callers.len() == MAX_CALLERS {
                    return None;
                }
                callers.push(site);
            }
        }
    }
    if callers.is_empty() {
        return None;
    }
    let commits = range.commits()?;
    let fact = text_for(&change, &anchor.path, &callers, &commits, wording)?;
    range.current(root, review.selectors()).then_some(())?;
    fact.finish(evidence.verify_cited(root)?)
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let ((slot, review), gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        (
            request_for(
                cx.s.fact_caller_regressions,
                &hooks.sessions,
                cx.key,
                root,
                ticket,
            )?,
            hooks.generated.clone(),
        )
    };
    let anchor = returned.iter().find(|item| eligible(&item.path))?.clone();
    let cutoff = resolution_deadline(Instant::now(), deadline)?;
    let mut resolution = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        cutoff + FALLBACK_RESERVE,
        FALLBACK_RESERVE,
    )
    .ok()?;
    let root_path = std::path::PathBuf::from(root);
    let index_name = index.to_owned();
    let state = cx.state.clone();
    let runtime = tokio::runtime::Handle::current();
    let wording = cx.wording;
    let evidence = resolution.blocking(SCAN_LIMITS, move |scan| {
        prepare(&root_path, &review, &anchor, scan, cutoff, wording, |name| {
            let args = json!({"name": name, "limit": MAX_REFERENCES, "max_bytes": 8192, "verification": "off"});
            let call = open_call(&index_name, "airk_references", args.as_object()?.clone());
            let response = runtime.block_on(generated::within(cutoff, open_reads::response(&state, call)))?;
            references(&response, scan)
        })
    }).await.ok()??;
    let id = format!(
        "n1:{}",
        framed_digest(
            b"airk.bearing.n1/1",
            &[
                index.as_bytes(),
                evidence.root().as_os_str().as_encoded_bytes(),
                evidence.text().as_bytes()
            ]
        )
    );
    let reply = admit_after_read(cx, &id, evidence, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ReviewChange, root)
            .is_some_and(|request| request.id == slot)
    });
    let reply = if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    };
    Some(Ok(reply))
}

#[cfg(test)]
mod tests;

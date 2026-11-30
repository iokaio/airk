// SPDX-License-Identifier: Apache-2.0
//! N1: revision-bound source evidence for a review. Index hits only nominate
//! candidates. The live and committed bytes determine every cited site.

mod syntax;

use super::revision_history::{ReviewRange, resolution_deadline};
use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated, open_call, open_reads};
use airk_core::agent_assist::{
    hook::Observation,
    session::{SessionKey, Sessions, Ticket},
    valid_history_path,
};
use airk_core::{identity::framed_digest, service::ControlResponse};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fmt::Write, path::Path, sync::atomic::AtomicBool};
use syntax::{Code, Language};
use tokio::time::Instant;

const MAX_FILES: usize = 8;
const MAX_CALLERS: usize = 6;
const MAX_REFERENCES: usize = 24;
const MAX_REFERENCE_REPLY: usize = 64 * 1024;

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
) -> Option<Review> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let (base, head) = sessions.review_change(key, root)?;
    Some(Review(base.to_owned(), head.to_owned()))
}

fn eligible(path: &str) -> bool {
    valid_history_path(path) && Language::for_path(path).is_some()
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Site {
    path: String,
    line: u32,
}

fn references(response: &ControlResponse) -> Option<Vec<Site>> {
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
    let body: Value = serde_json::from_str(text).ok()?;
    let hits = body["evidence"]["hits"].as_array()?;
    if hits.len() > MAX_REFERENCES {
        return None;
    }
    Some(
        hits.iter()
            .filter_map(|hit| {
                let cite = &hit["citation"];
                let path = cite["path"].as_str()?;
                let line = u32::try_from(cite["start_line"].as_u64()?).ok()?;
                (eligible(path) && line != 0 && cite["end_line"].as_u64()? == u64::from(line)).then(
                    || Site {
                        path: path.to_owned(),
                        line,
                    },
                )
            })
            .collect(),
    )
}

/// One A22 store and one after-tool gate cover the range and both blobs of
/// every nominated path. Source bytes and index excerpts never reach the reply.
fn prepare(
    root: &Path,
    review: &Review,
    anchor: &Observation,
    cancel: &AtomicBool,
    deadline: Instant,
    lookup: impl FnOnce(&str) -> Option<Vec<Site>>,
) -> Option<String> {
    let mut range = ReviewRange::open(root, review.selectors(), cancel, deadline)?;
    let (base, head) = range.blobs(&anchor.path)?;
    if base == head || !range.matches_live(&anchor.path, &head) {
        return None;
    }
    let text = std::str::from_utf8(&head).ok()?;
    let seen = generated::observed_lines(text, std::slice::from_ref(anchor))?;
    let base_code = Code::parse(&anchor.path, &base, cancel)?;
    let head_code = Code::parse(&anchor.path, &head, cancel)?;
    let change = head_code.change_from(&base_code, &seen)?;
    if cancel.load(std::sync::atomic::Ordering::Relaxed) || Instant::now() >= deadline {
        return None;
    }
    let mut sites = lookup(change.name)?;
    if sites.len() > MAX_REFERENCES {
        return None;
    }
    sites.retain(|site| {
        eligible(&site.path)
            && site.path != anchor.path
            && Language::for_path(&site.path) == Some(head_code.lang)
            && (head_code.lang != Language::Rust
                || syntax::rust_source(&site.path)
                    .zip(syntax::rust_source(&anchor.path))
                    .is_some_and(|(a, b)| a.0 == b.0))
    });
    sites.sort();
    sites.dedup();
    let files: BTreeSet<_> = sites.iter().map(|site| site.path.as_str()).collect();
    if files.len() >= MAX_FILES {
        return None;
    }
    let mut callers = Vec::new();
    let mut verified = Vec::new();
    for path in files {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) || Instant::now() >= deadline {
            return None;
        }
        let Some((base_caller, head_caller)) = range.blobs(path) else {
            continue;
        };
        if base_caller != head_caller || !range.matches_live(path, &head_caller) {
            continue;
        }
        let Some(code) = Code::parse(path, &head_caller, cancel) else {
            continue;
        };
        let start = callers.len();
        for site in sites.iter().filter(|site| site.path == path) {
            if code.calls(&change, site.line) {
                if callers.len() == MAX_CALLERS {
                    return None;
                }
                callers.push(site);
            }
        }
        if callers.len() != start {
            verified.push((path, head_caller));
        }
    }
    if callers.is_empty()
        || !range.matches_live(&anchor.path, &head)
        || !verified
            .iter()
            .all(|(path, bytes)| range.matches_live(path, bytes))
        || !range.current(root, review.selectors())
    {
        return None;
    }

    let commits = range.commits();
    let mut out = String::from("Caller review evidence");
    for (i, label) in ["Base", "Head"].into_iter().enumerate() {
        let (start, end) = change.spans[i];
        let _ = write!(
            out,
            "\n{label} {}: `{}`:{start}-{end}. Changed {} at `{}`:{}.",
            commits[i], anchor.path, change.kind, anchor.path, change.sites[i]
        );
    }
    for caller in callers {
        let _ = write!(
            out,
            "\n- Unchanged direct caller at `{}`:{}.",
            caller.path, caller.line
        );
    }
    out.push_str("\nThe behavior difference must be established by running or reasoning about the caller. Bearing did not observe it.");
    Some(out)
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (review, gate) = {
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
    let root_path = std::path::PathBuf::from(root);
    let index_name = index.to_owned();
    let state = cx.state.clone();
    let runtime = tokio::runtime::Handle::current();
    let request = review.clone();
    let result = generated::run(&gate, format!("{:?}", cx.key), cutoff, move |cancel| {
        prepare(&root_path, &request, &anchor, cancel, cutoff, |name| {
            let args = json!({"name": name, "limit": MAX_REFERENCES, "max_bytes": 8192, "verification": "off"});
            let call = open_call(&index_name, "airk_references", args.as_object()?.clone());
            // A blocking worker holds the shared slot through the bounded async lookup.
            let response = runtime.block_on(generated::within(cutoff, open_reads::response(&state, call)))?;
            references(&response)
        })
    }).await;
    let generated::Run::Done(Some(text)) = result else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let fact = format!(
        "n1:{}",
        framed_digest(
            b"airk.bearing.n1/1",
            &[index.as_bytes(), root.as_bytes(), text.as_bytes()]
        )
    );
    let reply = admit_legacy_after_read(cx, &fact, text, cutoff, |sessions| {
        sessions.review_change(cx.key, root) == Some(review.selectors())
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

// SPDX-License-Identifier: Apache-2.0
//! Verify a committed range and rooted handoff evidence for Bearing N32.

use super::{RESOLUTION, recognizers, store};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    agent_assist::{
        history_receipt_selector,
        hook::{Observation, line_sha256},
        session::{HandoffRequest, SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
        valid_history_path,
    },
    identity::framed_digest,
};
use std::path::{Path, PathBuf};
use tokio::time::Instant;

pub(super) const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 32 * 1024,
    bytes: 1024 * 1024,
};

fn request_for<'a>(
    enabled: bool,
    sessions: &'a Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, &'a HandoffRequest)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::ChangeHandoff, root)?;
    let TaskPayload::ChangeHandoff(request) = slot.payload else {
        return None;
    };
    Some((slot.id, request))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (id, request, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let (id, request) = request_for(
            cx.s.fact_change_handoff,
            &hooks.sessions,
            cx.key,
            root,
            ticket,
        )?;
        (id, request.clone(), hooks.generated.clone())
    };
    let anchor = returned
        .iter()
        .find(|item| eligible(&item.path, &request))?
        .clone();

    let ordinary = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let deadline = deadline.min(Instant::now() + RESOLUTION + FALLBACK_RESERVE);
    let Ok(mut resolution) =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return ordinary();
    };
    let cutoff = resolution.deadline();
    let root_path = PathBuf::from(root);
    let wording = cx.wording;
    let Ok(Some(fact)) = resolution
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(&root_path, &request, &anchor, scan, cutoff, wording)
        })
        .await
    else {
        return ordinary();
    };
    let fact_id = format!(
        "n32:{}",
        framed_digest(
            b"airk.bearing.n32/1",
            &[index.as_bytes(), root.as_bytes(), fact.text().as_bytes()]
        )
    );
    let reply = admit_after_read(cx, &fact_id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ChangeHandoff, root)
            .is_some_and(|slot| slot.id == id)
    });
    if reply.reason == HookReason::Late {
        ordinary()
    } else {
        Some(Ok(reply))
    }
}

fn eligible(path: &str, request: &HandoffRequest) -> bool {
    if !valid_history_path(path) {
        return false;
    }
    match &request.handoff {
        Some(handoff) => {
            handoff == path
                || request.receipts.iter().any(|name| {
                    history_receipt_selector(name).is_some_and(|(receipt, _)| receipt == path)
                })
                || path.ends_with(".diff")
        }
        None => {
            path.ends_with(".md")
                && path.rsplit('/').next().is_some_and(|name| {
                    name.split(['-', '_', '.'])
                        .any(|part| part.eq_ignore_ascii_case("handoff"))
                })
        }
    }
}

fn load(evidence: &mut Evidence<'_>, scan: &ScanBudget<'_>, path: &str) -> Option<String> {
    let text = evidence.load(path).ok()??;
    scan.charge_bytes(text.len()).ok()?;
    Some(text)
}

fn witnessed(text: &str, anchor: &Observation, scan: &ScanBudget<'_>) -> Option<()> {
    let (first, last) = (anchor.first_line?, anchor.last_line?);
    if !anchor.valid() || anchor.line_sha256.is_empty() {
        return None;
    }
    let mut hashes = anchor.line_sha256.iter();
    for item in scan.iter(text.split('\n').enumerate().take(last as usize)) {
        let (index, line) = item.ok()?;
        if index + 1 >= first as usize && line_sha256(line) != *hashes.next()? {
            return None;
        }
    }
    hashes.next().is_none().then_some(())
}

#[derive(Default)]
struct Markdown {
    fence: Option<(u8, usize)>,
    comment: bool,
}

impl Markdown {
    fn visible<'a>(&mut self, line: &'a str) -> Option<Option<&'a str>> {
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        if self.comment {
            self.comment = !trimmed.contains("-->");
            return Some(None);
        }
        if let Some((fence, length)) = self.fence {
            let run = trimmed.bytes().take_while(|&byte| byte == fence).count();
            if indent <= 3 && run >= length && trimmed[run..].trim().is_empty() {
                self.fence = None;
            }
            return Some(None);
        }
        if indent > 3 || trimmed.starts_with(['\t', '>']) {
            return Some(None);
        }
        if let Some(mark @ (b'\x60' | b'~')) = trimmed.bytes().next() {
            let run = trimmed.bytes().take_while(|&byte| byte == mark).count();
            if run >= 3 {
                self.fence = Some((mark, run));
                return Some(None);
            }
        }
        if let Some((_, after_open)) = trimmed.split_once("<!--") {
            self.comment = !after_open.contains("-->");
            return Some(None);
        }
        // Other HTML can conceal headings across lines. Decline the document.
        (!trimmed.starts_with('<')).then_some((indent == 0).then(|| trimmed.trim_end()))
    }
}

fn pending_lines(text: &str, scan: &ScanBudget<'_>) -> Option<Vec<u64>> {
    let mut markdown = Markdown::default();
    let mut pending_section = false;
    let mut pending = Vec::new();
    for item in scan.iter(text.lines().enumerate()) {
        let (index, line) = item.ok()?;
        let Some(line) = markdown.visible(line)? else {
            continue;
        };
        let heading_level = line.bytes().take_while(|&byte| byte == b'#').count();
        let name = &line[heading_level..];
        if (1..=6).contains(&heading_level) && (name.is_empty() || name.starts_with([' ', '\t'])) {
            let heading = name.trim().to_ascii_lowercase();
            pending_section = matches!(
                heading.as_str(),
                "next step"
                    | "next steps"
                    | "remaining steps"
                    | "pending steps"
                    | "unfinished steps"
            );
        } else if !line.is_empty()
            && (line.bytes().all(|byte| byte == b'=') || line.bytes().all(|byte| byte == b'-'))
        {
            pending_section = false;
        } else if pending_section
            && (line
                .strip_prefix("- [ ] ")
                .is_some_and(|body| !body.is_empty())
                || line.split_once(". ").is_some_and(|(number, body)| {
                    !body.starts_with('[')
                        && !body.is_empty()
                        && number.len() <= 3
                        && number.bytes().all(|byte| byte.is_ascii_digit())
                        && number.parse::<u16>().is_ok_and(|value| value > 0)
                }))
        {
            if pending.len() == 4 {
                return None;
            }
            pending.push(index as u64 + 1);
        }
    }
    (!pending.is_empty()).then_some(pending)
}

fn markdown_receipt(
    text: &str,
    number: u32,
    head: &str,
    scan: &ScanBudget<'_>,
) -> Option<recognizers::Comparison> {
    let mut markdown = Markdown::default();
    let mut label = false;
    for item in scan.iter(text.lines().enumerate().take(number as usize)) {
        let (index, line) = item.ok()?;
        let line = markdown.visible(line)?;
        if index + 1 == number as usize {
            let oid = line
                .filter(|_| label)
                .and_then(|text| text.strip_prefix('\x60')?.strip_suffix('\x60'));
            return Some(oid.map_or(recognizers::Comparison::Unknown, |oid| {
                recognizers::compare(oid, false, head)
            }));
        }
        label = line.is_some_and(|text| {
            ["Built from:", "Source commit:", "Tested commit:"]
                .iter()
                .any(|tag| text.eq_ignore_ascii_case(tag))
        });
    }
    None
}

fn push_commit(text: &mut FactText, store: &store::Store<'_>, id: store::Id) -> Option<()> {
    let hex = store::hex(id);
    text.push(&render_token(
        TokenKind::GitCommit(store.commit_proof(id)?),
        &hex,
    )?)
}

pub(super) fn prepare(
    root: &Path,
    request: &HandoffRequest,
    anchor: &Observation,
    scan: &ScanBudget<'_>,
    deadline: Instant,
    wording: Wording,
) -> Option<VerifiedFact> {
    if !eligible(&anchor.path, request) {
        return None;
    }
    let token = scan.token();
    let mut evidence = Evidence::open(
        root,
        token,
        ReadLimits {
            files: 6, // One anchor, a separately named handoff, and up to four receipts.
            file_bytes: 256 * 1024,
            total_bytes: SCAN_LIMITS.bytes as u64,
        },
    )
    .ok()?;
    let mut store = store::Store::open_verified(root, token.flag(), deadline).ok()?;
    let base = store.resolve(&request.base).ok()?;
    let head = store.resolve(&request.head).ok()?;
    let range = store.range(&base, &head).ok()?;
    let anchor_text = load(&mut evidence, scan, &anchor.path)?;
    witnessed(&anchor_text, anchor, scan)?;
    let head_id = store::hex(range.head);
    if anchor.path.ends_with(".diff") {
        let mut lines = anchor_text.lines();
        let matches_base = lines.next().and_then(|line| line.strip_prefix("base "))
            == Some(store::hex(range.base).as_str());
        let matches_head =
            lines.next().and_then(|line| line.strip_prefix("head ")) == Some(head_id.as_str());
        if !matches_base
            || !matches_head
            || !lines
                .next()
                .is_some_and(|line| line.starts_with("diff --git "))
        {
            return None;
        }
    }
    let handoff_path = request.handoff.as_deref().unwrap_or(&anchor.path);
    let separate;
    let handoff = if handoff_path == anchor.path {
        &anchor_text
    } else {
        separate = load(&mut evidence, scan, handoff_path)?;
        &separate
    };
    let pending = pending_lines(handoff, scan)?;
    let status = match store.handoff_blob(range.head, handoff_path) {
        Ok(Some(blob)) => {
            scan.charge_bytes(blob.len()).ok()?;
            match recognizers::normalized(&blob) {
                Some(blob) if blob == handoff.replace("\r\n", "\n") => "verified at head",
                Some(_) => "unverified at head (different_blob)",
                None => "unverified at head (invalid_blob)",
            }
        }
        Ok(None) => "unverified at head (missing_blob)",
        Err(store::Error::Late) => return None,
        Err(store::Error::Limit) => "unverified at head (tree_limit)",
        Err(_) => "unverified at head (invalid_blob)",
    };

    let mut text = FactText::new(wording.max_bytes);
    text.literal("Committed range: ")?;
    push_commit(&mut text, &store, range.base)?;
    text.literal("..")?;
    push_commit(&mut text, &store, range.head)?;
    text.literal(" (")?;
    let count = range.commits.len().to_string();
    text.push(&render_token(TokenKind::Value, &count)?)?;
    text.literal(if range.commits.len() == 1 {
        " commit)."
    } else {
        " commits)."
    })?;
    text.literal(" Dirty and untracked changes are outside this range.")?;
    if range.commits.len() > 1 {
        text.literal("\nCommit IDs:")?;
        for id in scan.iter(range.commits) {
            text.literal(" ")?;
            push_commit(&mut text, &store, id.ok()?)?;
        }
    }
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    for selector in scan.iter(&request.receipts) {
        let (path, line) = history_receipt_selector(selector.ok()?)?;
        let separate;
        let source = if path == anchor.path {
            &anchor_text
        } else {
            separate = load(&mut evidence, scan, path)?;
            &separate
        };
        let state = if path.ends_with(".json") {
            recognizers::compare_json(source, &head_id).unwrap_or(recognizers::Comparison::Unknown)
        } else if let Some(line) = line {
            markdown_receipt(source, line, &head_id, scan)?
        } else {
            recognizers::Comparison::Unknown
        };
        text.literal("\n- Receipt ")?;
        text.push(&render_citation(
            path,
            line.map(|line| line_anchor(line.into())),
            style,
        )?)?;
        text.literal(" — ")?;
        text.literal(state.label())?;
    }
    text.literal("\n- Pending steps (")?;
    text.literal(status)?;
    text.literal("):")?;
    for line in scan.iter(pending) {
        text.literal(" ")?;
        text.push(&render_citation(
            handoff_path,
            Some(line_anchor(line.ok()?)),
            style,
        )?)?;
    }

    if store.resolve(&request.base).ok()? != base
        || store.resolve(&request.head).ok()? != head
        || !store.same_root(root).ok()?
    {
        return None;
    }
    let fact = text.finish(evidence.verify_cited(root)?)?;
    scan.charge_bytes(fact.text().len()).ok()?;
    Some(fact)
}

fn line_anchor(first: u64) -> LineAnchor {
    LineAnchor {
        first,
        through: None,
        outside: false,
    }
}

#[cfg(test)]
mod tests;

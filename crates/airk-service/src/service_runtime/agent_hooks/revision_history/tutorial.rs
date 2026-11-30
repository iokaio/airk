// SPDX-License-Identifier: Apache-2.0
//! Bearing N10. Bind observed guide commands to a verified parser at a release tag.

mod guide;
mod parser;

use super::{resolution_deadline, store::Store};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    agent_assist::{
        hook::Observation,
        session::{SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket, TutorialRequest},
        valid_history_path,
    },
    identity::{Sha256Digest, framed_digest},
};
use parser::{Catalog, MAX_SOURCE, Parser};
use std::path::{Path, PathBuf};
use tokio::time::Instant;

/// Historical blobs and the two observed files, plus one live-prose pass over the guide.
const LIMITS: ScanLimits = ScanLimits {
    matches: 5 * MAX_SOURCE,
    bytes: 5 * MAX_SOURCE,
};

fn request(
    enabled: bool,
    sessions: &mut Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
    returned: &[Observation],
) -> Option<(TaskId, TutorialRequest)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let mut script = None;
    let mut guide = None;
    for item in returned
        .iter()
        .filter(|item| item.first_line.is_some() && item.valid() && valid_history_path(&item.path))
    {
        if Parser::for_path(&item.path).is_some() {
            if script.replace(item).is_some() {
                return None;
            }
        } else if item.path.ends_with(".md") && guide.replace(item).is_some() {
            return None;
        }
    }
    if script.is_none() && guide.is_none() {
        return None;
    }
    sessions.note_tutorial_reads(key, root, script, guide)?;
    let slot = sessions.task_slot(key, TaskKind::Tutorial, root)?;
    let TaskPayload::Tutorial(request) = slot.payload else {
        return None;
    };
    request.script.as_ref()?;
    request.guide.as_ref()?;
    Some((slot.id, request.clone()))
}

struct Prepared {
    fact: VerifiedFact,
    revision_key: Sha256Digest,
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let ((slot, request), gate) = {
        let mut hooks = cx.state.agent_hooks.lock().ok()?;
        (
            request(
                cx.s.fact_release_parameters,
                &mut hooks.sessions,
                cx.key,
                root,
                ticket,
                returned,
            )?,
            hooks.generated.clone(),
        )
    };
    let cutoff = resolution_deadline(Instant::now(), deadline)?;
    let mut work = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        cutoff + FALLBACK_RESERVE,
        FALLBACK_RESERVE,
    )
    .ok()?;
    let historical_root = PathBuf::from(root);
    let evidence_request = request.clone();
    let wording = cx.wording;
    let prepared = work
        .blocking(LIMITS, move |scan| {
            prepare(&historical_root, &evidence_request, scan, cutoff, wording)
        })
        .await
        .ok()??;
    let id = format!(
        "n10:{}",
        framed_digest(
            b"airk.bearing.n10/2",
            &[
                index.as_bytes(),
                prepared.fact.root().as_os_str().as_encoded_bytes(),
                prepared.revision_key.as_bytes()
            ],
        )
    );
    let reply = admit_after_read(cx, &id, prepared.fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::Tutorial, root)
            .is_some_and(|current| {
                current.id == slot
                    && matches!(current.payload, TaskPayload::Tutorial(reads) if reads == &request)
            })
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

fn prepare(
    root: &Path,
    request: &TutorialRequest,
    scan: &ScanBudget<'_>,
    cutoff: Instant,
    wording: Wording,
) -> Option<Prepared> {
    let script = request.script.as_ref()?;
    let guide = request.guide.as_ref()?;
    let kind = Parser::for_path(&script.path)?;
    let mut store = Store::open(root, scan.token().flag(), cutoff).ok()?;
    let tag_ref = format!("refs/tags/{}", request.tag);
    let release = store.resolve(&tag_ref).ok()?;
    let head = store.resolve("HEAD").ok()?;
    if !store.on_first_parent(release.commit, head.commit).ok()? {
        return None;
    }
    let released = historical_blob(&mut store, release.commit, &script.path, scan)?;
    let current = historical_blob(&mut store, head.commit, &script.path, scan)?;
    let mut evidence = Evidence::open(
        root,
        scan.token(),
        ReadLimits {
            files: 2,
            file_bytes: MAX_SOURCE as u64,
            total_bytes: (2 * MAX_SOURCE) as u64,
        },
    )
    .ok()?;
    let live = observed(&mut evidence, script, scan)?;
    if current != live {
        return None;
    }
    let guide_text = observed(&mut evidence, guide, scan)?;
    let at_tag = kind.read(&released, scan)?;
    let at_head = kind.read(&current, scan)?;
    let examples = guide::inspect(&guide_text, guide, &script.path, kind, &at_tag, scan)?;
    let text = render(
        &request.tag,
        [&script.path, &guide.path],
        kind,
        [&at_tag, &at_head],
        &examples,
        wording,
        scan,
    )?;
    if store.same_root(root) != Ok(true)
        || store.resolve(&tag_ref).ok()? != release
        || store.resolve("HEAD").ok()? != head
    {
        return None;
    }
    let revision_key = framed_digest(
        b"airk.bearing.n10.revisions/2",
        &[
            request.tag.as_bytes(),
            &release.commit,
            &head.commit,
            script.path.as_bytes(),
        ],
    );
    let fact = text.finish(evidence.verify_cited(root)?)?;
    Some(Prepared { fact, revision_key })
}

fn historical_blob(
    store: &mut Store<'_>,
    commit: super::store::Id,
    path: &str,
    scan: &ScanBudget<'_>,
) -> Option<String> {
    let bytes = store.handoff_blob(commit, path).ok()??;
    if bytes.len() > MAX_SOURCE {
        return None;
    }
    scan.charge_bytes(bytes.len()).ok()?;
    super::recognizers::normalized(&bytes)
}

fn observed(
    evidence: &mut Evidence<'_>,
    anchor: &Observation,
    scan: &ScanBudget<'_>,
) -> Option<String> {
    let source = evidence.load(&anchor.path).ok()??;
    scan.charge_bytes(source.len()).ok()?;
    let source = source.replace("\r\n", "\n");
    generated::observed_lines(&source, std::slice::from_ref(anchor))?;
    Some(source)
}

fn render(
    tag: &str,
    [script, guide]: [&str; 2],
    parser: Parser,
    [at_tag, at_head]: [&Catalog; 2],
    examples: &guide::Examples<'_>,
    wording: Wording,
    scan: &ScanBudget<'_>,
) -> Option<FactText> {
    let mut out = FactText::new(wording.max_bytes);
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let cite = |path: &str, line: u32| {
        render_citation(
            path,
            Some(LineAnchor {
                first: line.into(),
                through: None,
                outside: true,
            }),
            style,
        )
    };
    let tag = render_token(TokenKind::Value, tag)?;
    let historical = |out: &mut FactText, line: u32| -> Option<()> {
        out.literal(" at line ")?;
        out.push(&render_token(TokenKind::Value, &line.to_string())?)?;
        out.literal(" of ")?;
        out.push(&tag)?;
        out.literal(" (")?;
        out.push(&render_citation(script, None, style)?)?;
        out.literal(")")
    };
    out.literal("Release parameters for tag ")?;
    out.push(&tag)?;
    out.literal(" (")?;
    out.literal(parser.label())?;
    out.literal(")\nEntry ")?;
    out.push(&render_citation(script, None, style)?)?;
    out.literal("\nGuide command at ")?;
    out.push(&cite(guide, examples.command_line)?)?;
    if at_tag.is_empty() {
        out.literal("\nThe tag declares no literal parameters.")?;
    } else {
        out.literal("\nDeclared at the tag")?;
        for entry in scan.iter(at_tag.values()) {
            let entry = entry.ok()?;
            out.literal("\n- ")?;
            out.push(&render_token(TokenKind::Value, &entry.name)?)?;
            historical(&mut out, entry.line)?;
        }
    }
    for (heading, want, other, at_release) in [
        ("\nAdded after ", at_head, at_tag, false),
        ("\nRemoved after ", at_tag, at_head, true),
    ] {
        let mut any = false;
        for entry in scan.iter(want.values()) {
            let entry = entry.ok()?;
            if !parser.excludes_name(other, &entry.name) {
                continue;
            }
            if !any {
                out.literal(heading)?;
                out.push(&tag)?;
                any = true;
            }
            out.literal("\n- ")?;
            out.push(&render_token(TokenKind::Value, &entry.name)?)?;
            if at_release {
                historical(&mut out, entry.line)?;
            } else {
                out.literal(" at ")?;
                out.push(&cite(script, entry.line)?)?;
            }
        }
    }
    for item in scan.iter(&examples.unsupported) {
        let &(line, flag) = item.ok()?;
        out.literal("\n- ")?;
        out.push(&cite(guide, line)?)?;
        out.literal(" names ")?;
        out.push(&render_token(TokenKind::Value, flag)?)?;
        out.literal(" outside the declarations for ")?;
        out.push(&tag)?;
        out.literal(".")?;
    }
    if examples.truncated {
        out.literal("\nAdditional unmatched guide flags omitted.")?;
    }
    Some(out)
}

#[cfg(test)]
mod tests;

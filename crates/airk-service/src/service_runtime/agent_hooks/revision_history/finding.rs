// SPDX-License-Identifier: Apache-2.0
//! Bearing N7. Verify the same behavioral witness before comparing recorded outcomes.

use super::{
    RESOLUTION,
    recognizers::{Comparison, compare, normalized},
    store::{self, Id, Store},
};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::Evidence,
    evidence::ReadLimits,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    agent_assist::{
        hook::{Observation, line_sha256},
        receipt::TestOutcome,
        session::{
            FindingReviewRequest, SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket,
        },
    },
    identity::framed_digest,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::time::Instant;

const MAX_WITNESS_BYTES: usize = 64 * 1024;
const MAX_LINE_BYTES: usize = 4096;
const MAX_RECEIPT_BYTES: usize = 4096;
const SCAN: ScanLimits = ScanLimits {
    matches: 8192,
    bytes: 3 * MAX_WITNESS_BYTES + MAX_RECEIPT_BYTES,
};
const READS: ReadLimits = ReadLimits {
    files: 2,
    file_bytes: MAX_WITNESS_BYTES as u64,
    total_bytes: (MAX_WITNESS_BYTES + MAX_RECEIPT_BYTES) as u64,
};

fn request_for<'a>(
    enabled: bool,
    sessions: &'a Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, &'a FindingReviewRequest)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::FindingReview, root)?;
    let TaskPayload::FindingReview(request) = slot.payload else {
        return None;
    };
    Some((slot.id, request))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    observations: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (id, request, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let (id, request) = request_for(
            cx.s.fact_finding_review,
            &hooks.sessions,
            cx.key,
            root,
            ticket,
        )?;
        (id, request.clone(), hooks.generated.clone())
    };
    if !observations.iter().any(|item| item.path == request.witness) {
        return None;
    }
    let ordinary = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let until = deadline.min(Instant::now() + RESOLUTION + FALLBACK_RESERVE);
    let Ok(mut resolution) =
        Resolution::begin(&gate, format!("{:?}", cx.key), until, FALLBACK_RESERVE)
    else {
        return ordinary();
    };
    let root_path = PathBuf::from(root);
    let cutoff = resolution.deadline();
    let wording = cx.wording;
    let observed = observations.to_vec();
    let Ok(Some(fact)) = resolution
        .blocking(SCAN, move |scan| {
            prepare(&root_path, &request, &observed, scan, cutoff, wording)
        })
        .await
    else {
        return ordinary();
    };
    let fact_id = format!(
        "n7:{}",
        framed_digest(
            b"airk.bearing.n7/1",
            &[
                index.as_bytes(),
                fact.root().as_os_str().as_encoded_bytes(),
                fact.text().as_bytes(),
            ],
        )
    );
    let reply = admit_after_read(cx, &fact_id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::FindingReview, root)
            .is_some_and(|slot| slot.id == id)
    });
    if reply.reason == HookReason::Late {
        ordinary()
    } else {
        Some(Ok(reply))
    }
}

fn observed_witness(
    live: &str,
    path: &str,
    observed: &[Observation],
    scan: &ScanBudget<'_>,
) -> Option<LineAnchor> {
    let mut range = None;
    for item in scan.iter(observed) {
        let item = item.ok()?;
        if item.path != path {
            continue;
        }
        if !item.valid() || item.line_sha256.is_empty() || range.is_some() {
            return None;
        }
        let first = u64::from(item.first_line?);
        let last = u64::from(item.last_line?);
        let mut fingerprints = item.line_sha256.iter();
        for line in scan.iter(
            live.split('\n')
                .skip(first as usize - 1)
                .take((last - first + 1) as usize),
        ) {
            let line = line.ok()?;
            if line.len() > MAX_LINE_BYTES || line_sha256(line) != *fingerprints.next()? {
                return None;
            }
        }
        if fingerprints.next().is_some() {
            return None;
        }
        range = Some(LineAnchor {
            first,
            through: (first < last).then_some(last),
            outside: false,
        });
    }
    range
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt<'a> {
    witness: &'a str,
    witness_sha256: &'a str,
    #[serde(borrow)]
    prior: Run<'a>,
    #[serde(borrow)]
    current: Run<'a>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run<'a> {
    source_commit: &'a str,
    clean: bool,
    outcome: TestOutcome,
}

#[derive(Clone, Copy)]
enum Reported {
    Resolved,
    Open,
}

impl Reported {
    fn text(self) -> &'static str {
        match self {
            Self::Resolved => {
                "Recorded witness: failed at the base and passed at the candidate. The receipt supports resolution under this witness."
            }
            Self::Open => {
                "Recorded witness: failed at the base and failed at the candidate. The finding remains open under this witness."
            }
        }
    }
}

fn reported(
    text: &str,
    request: &FindingReviewRequest,
    revisions: (Id, Id),
    witness: &[u8],
) -> Option<Reported> {
    let record: Receipt<'_> = serde_json::from_str(text).ok()?;
    let (base, head) = revisions;
    if record.witness != request.witness
        || record.witness_sha256 != format!("{:x}", Sha256::digest(witness))
        || compare(
            record.prior.source_commit,
            record.prior.clean,
            &store::hex(base),
        ) != Comparison::Same
        || compare(
            record.current.source_commit,
            record.current.clean,
            &store::hex(head),
        ) != Comparison::Same
        || record.prior.outcome != TestOutcome::Failed
    {
        return None;
    }
    match record.current.outcome {
        TestOutcome::Passed => Some(Reported::Resolved),
        TestOutcome::Failed => Some(Reported::Open),
        TestOutcome::Ignored => None,
    }
}

fn commit(text: &mut FactText, store: &Store<'_>, id: Id) -> Option<()> {
    let token = TokenKind::GitCommit(store.commit_proof(id)?);
    text.push(&render_token(token, &store::hex(id))?)
}

fn prepare(
    root: &Path,
    request: &FindingReviewRequest,
    observations: &[Observation],
    scan: &ScanBudget<'_>,
    cutoff: Instant,
    wording: Wording,
) -> Option<VerifiedFact> {
    render_token(TokenKind::Path, &request.witness)?;
    let mut evidence = Evidence::open(root, scan.token(), READS).ok()?;
    let mut store = Store::open_verified(root, scan.token().flag(), cutoff).ok()?;
    let base = store.resolve(&request.base).ok()?;
    let candidate = store.resolve(&request.head).ok()?;
    let head = store.resolve("HEAD").ok()?;
    if candidate.commit != head.commit || store.range(&base, &candidate).ok()?.commits.is_empty() {
        return None;
    }
    let live = evidence.load(&request.witness).ok()??;
    scan.charge_bytes(live.len()).ok()?;
    let anchor = observed_witness(&live, &request.witness, observations, scan)?;
    let new = store
        .observed_blob(candidate.commit, &request.witness)
        .ok()??;
    if new.len() > MAX_WITNESS_BYTES
        || normalized(&new).as_deref() != Some(&live.replace("\r\n", "\n"))
    {
        return None;
    }
    scan.charge_bytes(new.len()).ok()?;
    let previous = store.observed_blob(base.commit, &request.witness).ok()?;
    if let Some(old) = &previous {
        if old.len() > MAX_WITNESS_BYTES {
            return None;
        }
        scan.charge_bytes(old.len()).ok()?;
    }
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    let mut text = FactText::new(wording.max_bytes);
    text.literal("Finding re-review. Base ")?;
    commit(&mut text, &store, base.commit)?;
    text.literal(". Candidate ")?;
    commit(&mut text, &store, candidate.commit)?;
    text.literal(" descends from the base.\nCandidate witness at ")?;
    text.push(&render_citation(&request.witness, Some(anchor), style)?)?;
    if previous.as_deref() != Some(new.as_slice()) {
        text.literal(
            ". Witness evidence differs between the two revisions. Finding status unknown.",
        )?;
    } else {
        text.literal(". The witness file is unchanged across the two revisions.")?;
        let mut outcome = None;
        if let Some(path) = &request.receipt {
            render_token(TokenKind::Path, path)?;
            if let Some(receipt) = evidence.load(path).ok()? {
                scan.charge_bytes(receipt.len()).ok()?;
                if receipt.len() > MAX_RECEIPT_BYTES {
                    return None;
                }
                outcome = reported(&receipt, request, (base.commit, candidate.commit), &new)
                    .map(|result| (path, result));
            }
        }
        if let Some((path, outcome)) = outcome {
            text.literal("\n")?;
            text.literal(outcome.text())?;
            text.literal(" Receipt ")?;
            text.push(&render_citation(path, None, style)?)?;
            text.literal(".")?;
        } else {
            text.literal(" Finding status unknown. A comparable recorded result is required.")?;
        }
    }
    if store.resolve(&request.base).ok()? != base
        || store.resolve(&request.head).ok()? != candidate
        || store.resolve("HEAD").ok()? != head
        || !store.same_root(root).ok()?
    {
        return None;
    }
    let fact = text.finish(evidence.verify_cited(root)?)?;
    scan.charge_bytes(fact.text().len()).ok()?;
    Some(fact)
}

#[cfg(test)]
mod tests;

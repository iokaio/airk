// SPDX-License-Identifier: Apache-2.0
//! Snapshot the current request and recent session candidates with [snapshot].
//! Check the case's intent, then call [verify] with its existing evidence reader,
//! scan budget and a predicate selecting the files and sources it needs. Recheck
//! the dependencies at final admission if the case performs further work. The
//! bounded snapshot supports positive evidence. Cases own syntax and claim checks.
//!
//! Numbered Grep and content-bearing Read and AIRK results prove live agreement
//! with returned lines. Glob, filename-only Grep, public AIRK code locations
//! and prompt paths select a file for a fresh read. The file digest is the
//! verified revision. The observation's reported publication stays in intake.

use super::{
    Context,
    budget::{ScanBudget, Stop},
    case_insensitive,
    evidence::{Evidence, ReadFailure, VerifiedEvidence, valid_relative_path},
    observed_relative,
};
use airk_core::{
    agent_assist::{
        hook::{
            EvidenceCandidate, EvidenceSource, HookEvent, IndexedRevision, Observation,
            PromptClues, ToolEvidence, intent::RequestIntents, line_sha256,
        },
        locate::{Located, normalize},
        session::{Policy, SessionKey, Sessions},
    },
    catalog_management::CatalogSource,
    identity::Sha256Digest,
    index_catalog::{IndexId, SourceRootId},
};
use std::{collections::BTreeMap, ops::RangeInclusive, path::PathBuf};

#[derive(Clone, Copy)]
pub(super) struct IndexSource {
    index: IndexId,
    id: SourceRootId,
    singleton: bool,
}

pub(super) fn index_source(sources: &[CatalogSource], folder: &Located) -> Option<IndexSource> {
    let index = folder.index.parse().ok()?;
    let root = normalize(&folder.root, case_insensitive());
    let mut siblings = sources.iter().filter(|source| source.index_id == index);
    let first = siblings.next()?;
    let mut singleton = true;
    let mut matched = None;
    for source in std::iter::once(first).chain(siblings) {
        singleton &= source.id == first.id;
        if std::iter::once(&source.canonical_path)
            .chain(&source.aliases)
            .any(|path| normalize(path, case_insensitive()) == root)
            && matched.replace(source.id).is_some()
        {
            return None;
        }
    }
    Some(IndexSource {
        index,
        id: matched?,
        singleton,
    })
}

impl IndexSource {
    fn admits(self, revision: &IndexedRevision) -> bool {
        revision.index == self.index
            && revision
                .source_root
                .map_or(self.singleton, |source| source == self.id)
    }
}

pub(super) fn tool_candidates(
    event: &HookEvent,
    evidence: &ToolEvidence,
    folder: &Located,
    working_root: &str,
    source: Option<IndexSource>,
) -> Vec<EvidenceCandidate> {
    if matches!(
        evidence.source,
        EvidenceSource::AirkSearch | EvidenceSource::AirkRead | EvidenceSource::AirkLocations
    ) {
        if working_root != folder.root && !folder.relative.is_empty() {
            return Vec::new();
        }
        return evidence
            .indexed
            .iter()
            .filter_map(|item| {
                source.filter(|source| source.admits(&item.revision))?;
                valid_relative_path(&item.observation.path).then(|| EvidenceCandidate {
                    source: evidence.source,
                    observation: item.observation.clone(),
                    indexed: Some(item.revision.clone()),
                })
            })
            .collect();
    }
    event
        .observations
        .iter()
        .filter_map(|item| {
            let mut observation = item.clone();
            observation.path =
                observed_relative(&item.path, &event.cwd, &folder.index, working_root)?;
            Some(EvidenceCandidate {
                source: evidence.source,
                observation,
                indexed: None,
            })
        })
        .collect()
}

pub(super) fn note_prompt(
    sessions: &mut Sessions,
    policy: &Policy,
    key: &SessionKey,
    root: &str,
    folder: &Located,
    cwd: &str,
    clues: &PromptClues,
) {
    if clues.situation.is_empty() {
        return;
    }
    sessions.set_activation(key, root, &clues.situation);
    for path in clues.situation.paths() {
        if let Some(path) = observed_relative(path, cwd, &folder.index, root) {
            sessions.note_session_evidence(
                policy,
                key,
                root,
                EvidenceCandidate {
                    source: EvidenceSource::PromptPath,
                    observation: Observation {
                        path,
                        first_line: None,
                        last_line: None,
                        line_sha256: Vec::new(),
                    },
                    indexed: None,
                },
            );
        }
    }
}

/// One current-turn request and a bounded sample of the actor's evidence candidates.
#[allow(dead_code, reason = "Bearing cases adopt the shared activation API")]
pub(super) struct Activation {
    pub(super) request: RequestIntents,
    root: PathBuf,
    candidates: Vec<EvidenceCandidate>,
}

#[allow(dead_code, reason = "Bearing cases adopt the shared activation API")]
pub(super) fn snapshot(cx: &Context<'_>, root: &str) -> Option<Activation> {
    let ticket = cx.ticket.as_ref()?;
    let hooks = cx.state.agent_hooks.lock().ok()?;
    if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
        return None;
    }
    Some(Activation {
        request: hooks
            .sessions
            .activation(cx.key, ticket, root)
            .cloned()
            .unwrap_or_default(),
        root: PathBuf::from(root),
        candidates: hooks.sessions.session_evidence(cx.key, ticket, root),
    })
}

/// A source-addressed range whose bytes and containing worktree have been rechecked.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Bearing cases adopt the shared activation API")
)]
pub(super) struct VerifiedItem {
    pub(super) source: EvidenceSource,
    pub(super) path: String,
    pub(super) revision: Sha256Digest,
    pub(super) lines: RangeInclusive<u32>,
    pub(super) text: String,
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Bearing cases adopt the shared activation API")
)]
pub(super) struct VerifiedSessionEvidence {
    pub(super) items: Vec<VerifiedItem>,
    pub(super) proof: Option<VerifiedEvidence>,
}

/// The case selects by source and path. Reported provenance stays in the reader.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Bearing cases adopt the shared activation API")
)]
pub(super) struct CandidateSelection<'a> {
    pub(super) source: EvidenceSource,
    path: &'a str,
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Bearing cases adopt the shared activation API")
)]
impl CandidateSelection<'_> {
    pub(super) fn path(&self) -> &str {
        self.path
    }
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Bearing cases adopt the shared activation API")
)]
pub(super) fn verify(
    activation: &Activation,
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    select: impl Fn(CandidateSelection<'_>) -> bool,
) -> Result<VerifiedSessionEvidence, Stop> {
    scan.checkpoint()?;
    if !evidence.matches_root(&activation.root).unwrap_or(false) {
        return Err(Stop::Failed);
    }
    let mut items = Vec::new();
    let mut loaded = BTreeMap::new();
    for candidate in scan.iter(&activation.candidates) {
        let candidate = candidate?;
        if !select(CandidateSelection {
            source: candidate.source,
            path: candidate.path(),
        }) {
            continue;
        }
        let anchor = &candidate.observation;
        let path = &anchor.path;
        let ranged = matches!(
            candidate.source,
            EvidenceSource::ClaudeRead
                | EvidenceSource::GrepLines
                | EvidenceSource::AirkSearch
                | EvidenceSource::AirkRead
        );
        let indexed = matches!(
            candidate.source,
            EvidenceSource::AirkSearch | EvidenceSource::AirkRead | EvidenceSource::AirkLocations
        );
        let content_hash = candidate
            .indexed
            .as_ref()
            .and_then(|indexed| indexed.content_hash);
        if !valid_relative_path(path)
            || !anchor.valid()
            || indexed != candidate.indexed.is_some()
            || ranged != anchor.first_line.is_some()
            || content_hash.is_some() != (indexed && ranged)
        {
            continue;
        }
        let file = match loaded.entry(path) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let text = match evidence.load_charged(path, scan) {
                    Ok(text) => text,
                    Err(ReadFailure::Unusable | ReadFailure::PerFile) => None,
                    Err(ReadFailure::Limit) => return Err(Stop::Limit),
                    Err(ReadFailure::Stopped) => {
                        return Err(scan.checkpoint().err().unwrap_or(Stop::Cancelled));
                    }
                };
                entry.insert(text.zip(evidence.revision(path)))
            }
        };
        let Some((text, revision)) = file else {
            continue;
        };
        if content_hash.is_some_and(|hash| hash != *revision) {
            continue;
        }
        let Some((lines, text)) = live_span(text, anchor, scan)? else {
            continue;
        };
        scan.charge_bytes(text.len())?;
        items.push(VerifiedItem {
            source: candidate.source,
            path: path.clone(),
            revision: *revision,
            lines,
            text: text.to_owned(),
        });
    }
    let proof = if items.is_empty() {
        None
    } else {
        // A changed file or root invalidates the batch, even after every line matched.
        let proof = evidence.verify_cited_charged(&activation.root, scan);
        scan.checkpoint()?;
        Some(proof.ok_or(Stop::Failed)?)
    };
    scan.checkpoint()?;
    Ok(VerifiedSessionEvidence { items, proof })
}

fn live_span<'a>(
    text: &'a str,
    anchor: &Observation,
    scan: &ScanBudget<'_>,
) -> Result<Option<(RangeInclusive<u32>, &'a str)>, Stop> {
    let first = anchor.first_line.unwrap_or(1);
    let mut start = 0;
    let mut end = 0;
    let mut last = 0_u32;
    for line in scan.iter(text.split_inclusive('\n')) {
        let line = line?;
        last = last.checked_add(1).ok_or(Stop::Limit)?;
        if last < first {
            start += line.len();
        } else if let Some(bound) = anchor.last_line {
            let hash = &anchor.line_sha256[(last - first) as usize];
            if line_sha256(line.strip_suffix('\n').unwrap_or(line)) != *hash {
                return Ok(None);
            }
            if last == bound {
                return Ok(Some((first..=last, &text[start..end + line.len()])));
            }
        }
        end += line.len();
    }
    Ok((anchor.last_line.is_none() && last > 0).then_some((first..=last, text)))
}

#[cfg(test)]
mod tests;

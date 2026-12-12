// SPDX-License-Identifier: Apache-2.0
//! One project-admitted record operation for the private owner and browser.
use super::{State, open_reads};
use crate::workbench_records::{Lookup, RecordRepository, RecordScope, WriteResult, bind};
use airk_core::workbench_records::SnapshotStatus;
use airk_core::{
    agent_scope::CatalogListing,
    combined_reads::ResolvedSelection,
    index_catalog::{IndexId, QueryProjectId},
    workbench_records::{
        CitationRefusal, DispositionAction, DispositionCitation, ExcerptState,
        ProjectDispositionOutcome as Outcome, ProjectDispositionRequest, RecordBody, RecordDraft,
        SourceLocator, transfer::owner::DispositionWindow,
    },
};
use airk_store::service::workbench_records::{
    DispositionPublication, DispositionScope, ProjectCitation,
};
use anyhow::Result;
use serde_json::Value;
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

mod cases;

const SCOPE_CHANGED: &str = "workbench_disposition_scope_changed";
const RECORD_FAILED: &str = "workbench_records_request_failed";

pub(in crate::service_runtime) async fn project_disposition(
    state: &Arc<State>,
    project: QueryProjectId,
    request: ProjectDispositionRequest,
    window: Option<DispositionWindow>,
) -> Result<Value, &'static str> {
    let case = request.request.is_case();
    match project_disposition_inner(state, project, request, window).await {
        Err(SCOPE_CHANGED) if case => Ok(serde_json::json!(Outcome::CaseUnavailable {
            reason: airk_core::workbench_records::CaseRefusal::Stale,
        })),
        Err(code) if case && code == CitationRefusal::OutOfScope.code() => {
            Ok(serde_json::json!(Outcome::CaseUnavailable {
                reason: airk_core::workbench_records::CaseRefusal::OutOfScope,
            }))
        }
        other => other,
    }
}

async fn project_disposition_inner(
    state: &Arc<State>,
    project: QueryProjectId,
    request: ProjectDispositionRequest,
    window: Option<DispositionWindow>,
) -> Result<Value, &'static str> {
    let (reference, resolved, project_grant) = if let Some(window) = window {
        let grant = state
            .windows
            .lock()
            .map_err(|_| SCOPE_CHANGED)?
            .scope(&window.id, &window.lease)
            .map_err(|_| SCOPE_CHANGED)?;
        if grant.selection != request.selection || !grant.selection.project_ids.contains(&project) {
            return Err(SCOPE_CHANGED);
        }
        let control = state.control_root.clone();
        let reference = grant.selection_ref;
        let resolved = tokio::task::spawn_blocking(move || {
            airk_frontend::combined_frontend::observe_selection(
                &control,
                &reference,
                &grant.selection,
            )
        })
        .await
        .map_err(|_| SCOPE_CHANGED)?
        .map_err(|_| SCOPE_CHANGED)?;
        (reference, resolved, None)
    } else {
        let scope = super::super::browser_workbench::observe(state, project, &request.selection)
            .await
            .map_err(|_| SCOPE_CHANGED)?;
        (scope.reference, scope.resolved.clone(), Some(scope))
    };
    let gate = state.catalog_gate.clone().ok_or(SCOPE_CHANGED)?;
    let ticket = gate
        .begin_issue(
            request.selection.namespace,
            request.selection.expected_catalog_revision,
        )
        .map_err(|_| SCOPE_CHANGED)?;
    let listing = open_reads::listing(state, true).await?;
    if listing.namespace != request.selection.namespace
        || listing.revision != Some(request.selection.expected_catalog_revision)
    {
        return Err(SCOPE_CHANGED);
    }
    let root = state.control_root.clone();
    tokio::task::spawn_blocking(move || {
        let _grant = project_grant;
        let member = resolved
            .member(request.index_id)
            .filter(|member| member.project_ids().contains(&project))
            .ok_or(CitationRefusal::OutOfScope.code())?;
        let owner = RecordScope::new(
            request.index_id,
            member.scope.iter().map(|atom| atom.source_root_id),
        );
        let repo = bind(&root).map_err(|_| RECORD_FAILED)?;
        if matches!(&request.request, DispositionAction::Save { evidence, .. } if evidence.len() > 64) {
            return Err("workbench_disposition_evidence_limit");
        }
        gate.with_live_selection(ticket, &reference, || {
        if request.request.is_case() {
            let qualification = crate::service_runtime::case_receipts::Qualification {
                control: &root,
                listing: &listing,
                resolved: &resolved,
                project,
                index: request.index_id,
            };
            let outcome = cases::run(&repo, &owner, request, &qualification)?;
            let json = serde_json::to_value(outcome)?;
            super::require_response_bound(&json)?;
            return Ok(json);
        }
        let locators = match &request.request {
            DispositionAction::Save { evidence, .. } => {
                evidence.iter().map(|item| item.locator.clone()).collect()
            }
            DispositionAction::Reopen | DispositionAction::ReadDetail { .. } => {
                // Only read the owning note's locators before taking publication pins.
                let found = RefCell::new(Vec::new());
                repo.reopen_project_disposition(&owner, request.id, &|locator| {
                    found.borrow_mut().push(locator.clone());
                    Err(CitationRefusal::OutOfScope)
                })?;
                found.into_inner()
            }
            DispositionAction::QualifyCase { .. }
            | DispositionAction::AcceptCase { .. }
            | DispositionAction::ReopenCase
            | DispositionAction::ReadCaseDetail { .. }
            | DispositionAction::ReadCaseRun { .. } => unreachable!("case disposition has its own handler"),
        };
        let checked = CheckedCitations::prepare(&listing, &resolved, project, locators);
            let outcome = run(&repo, &owner, request, &checked)?;
            let json = serde_json::to_value(outcome)?;
            super::require_response_bound(&json)?;
            Ok::<_, anyhow::Error>(json)
        })
        .map_err(|_| SCOPE_CHANGED)?
        .map_err(|error| {
            error
                .downcast_ref::<CitationRefusal>()
                .map_or(RECORD_FAILED, |r| r.code())
        })
    })
    .await
    .map_err(|_| RECORD_FAILED)?
}

struct CheckedCitations {
    entries: Vec<(SourceLocator, Result<SnapshotStatus, CitationRefusal>)>,
    // A replaced slot or publication cannot overtake the SQLite record transaction.
    _publications: BTreeMap<IndexId, Option<DispositionPublication>>,
}

impl CheckedCitations {
    fn prepare(
        listing: &CatalogListing,
        scope: &ResolvedSelection,
        project: QueryProjectId,
        mut locators: Vec<SourceLocator>,
    ) -> Self {
        let mut publications = BTreeMap::new();
        locators.sort_by_key(|source| source.index_id);
        let mut entries = Vec::with_capacity(locators.len());
        for source in locators {
            let state = (|| {
                let member = scope
                    .member(source.index_id)
                    .ok_or(CitationRefusal::OutOfScope)?;
                let projects = member
                    .projects_for(source.source_root_id, &source.source_relative_path)
                    .map_err(|_| CitationRefusal::OutOfScope)?;
                if !projects.contains(&project) {
                    return Err(CitationRefusal::OutOfScope);
                }
                let index = listing
                    .indexes
                    .iter()
                    .find(|index| index.id == source.index_id && !index.tombstone)
                    .ok_or(CitationRefusal::OutOfScope)?;
                let roots = listing
                    .sources
                    .iter()
                    .filter(|root| root.index_id == source.index_id && root.enabled);
                let (root, virtual_path) =
                    DispositionPublication::locate(&index.backing, roots, &source)?;
                let publication = publications
                    .entry(index.id)
                    .or_insert_with(|| DispositionPublication::open(&index.backing).ok());
                publication
                    .as_ref()
                    .map_or(Ok(SnapshotStatus::CouldNotVerify), |publication| {
                        publication.check(&virtual_path, root, &source)
                    })
            })();
            entries.push((source, state));
        }
        Self {
            entries,
            _publications: publications,
        }
    }

    fn check(&self, source: &SourceLocator) -> Result<SnapshotStatus, CitationRefusal> {
        self.entries
            .iter()
            .find(|(seen, _)| seen == source)
            .map_or(Err(CitationRefusal::OutOfScope), |(_, state)| *state)
    }
}

fn run(
    repo: &RecordRepository,
    owner: &RecordScope,
    request: ProjectDispositionRequest,
    checked: &CheckedCitations,
) -> Result<Outcome> {
    let check = |locator: &SourceLocator| checked.check(locator);
    match request.request {
        DispositionAction::QualifyCase { .. }
        | DispositionAction::AcceptCase { .. }
        | DispositionAction::ReopenCase
        | DispositionAction::ReadCaseDetail { .. }
        | DispositionAction::ReadCaseRun { .. } => {
            unreachable!("case disposition has its own handler")
        }
        DispositionAction::Save {
            disposition,
            author,
            text,
            evidence,
        } => {
            let note = RecordDraft {
                id: request.id,
                index_id: request.index_id,
                body: RecordBody::ReviewNote {
                    text,
                    author,
                    disposition: Some(disposition),
                    references: Vec::new(),
                },
            };
            let evidence = evidence
                .into_iter()
                .map(|item| {
                    if let Some(text) = &item.excerpt {
                        anyhow::ensure!(
                            airk_core::workbench_packet::detect_secret_source(
                                &item.locator.source_relative_path,
                                text
                            )
                            .is_none(),
                            "disposition evidence contains sensitive material"
                        );
                    }
                    Ok(RecordDraft {
                        id: item.id,
                        index_id: item.locator.index_id,
                        body: RecordBody::SelectedEvidence {
                            source: item.locator,
                            excerpt_state: if item.excerpt.is_some() {
                                ExcerptState::EditedExcerpt
                            } else {
                                ExcerptState::LocationOnly
                            },
                            excerpt: item.excerpt,
                            witnesses: Vec::new(),
                        },
                    })
                })
                .collect::<Result<_>>()?;
            Ok(
                match repo.save_disposition(
                    DispositionScope::Project {
                        owner,
                        check: &check,
                    },
                    note,
                    evidence,
                )? {
                    WriteResult::RecordingOff => Outcome::RecordingOff,
                    WriteResult::Accepted(saved) => Outcome::Saved {
                        id: saved.record.id,
                        saved_at_ms: saved.record.saved_at_ms,
                        retention: saved.record.retention,
                        capture: saved.record.capture,
                        evidence: saved.evidence,
                        evidence_omitted: saved.evidence_omitted,
                    },
                },
            )
        }
        action => {
            let opened = match repo.reopen_project_disposition(owner, request.id, &check)? {
                Lookup::Missing => return Ok(Outcome::Missing),
                Lookup::Expired => return Ok(Outcome::Expired),
                Lookup::Found(opened) => opened,
            };
            let RecordBody::ReviewNote {
                text,
                author,
                disposition: Some(disposition),
                ..
            } = opened.note.body
            else {
                anyhow::bail!("expected disposition note")
            };
            let detail = match action {
                DispositionAction::ReadDetail { record_id } => Some(record_id),
                _ => None,
            };
            if detail == Some(request.id) {
                return Ok(Outcome::NoteDetail {
                    id: request.id,
                    text,
                });
            }
            let mut citations = Vec::with_capacity(opened.citations.len());
            for item in opened.citations {
                match item {
                    ProjectCitation::Available(row, snapshot_status) => {
                        let RecordBody::SelectedEvidence {
                            source,
                            excerpt_state,
                            excerpt,
                            ..
                        } = row.body
                        else {
                            anyhow::bail!("expected selected evidence")
                        };
                        if detail == Some(row.id) {
                            return Ok(Outcome::EvidenceDetail {
                                id: row.id,
                                locator: source,
                                excerpt_state,
                                excerpt,
                                snapshot_status,
                            });
                        }
                        citations.push(DispositionCitation::Available {
                            id: row.id,
                            locator: source,
                            snapshot_status,
                        });
                    }
                    ProjectCitation::Unavailable { id, reason } => {
                        if detail == Some(id) {
                            return Err(reason.into());
                        }
                        citations.push(DispositionCitation::Unavailable { id, reason });
                    }
                }
            }
            if detail.is_some() {
                return Ok(Outcome::Missing);
            }
            Ok(Outcome::Found {
                id: request.id,
                author,
                disposition,
                saved_at_ms: opened.note.saved_at_ms,
                retention: opened.note.retention,
                citations,
            })
        }
    }
}

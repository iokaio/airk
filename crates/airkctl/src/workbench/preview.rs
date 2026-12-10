// SPDX-License-Identifier: Apache-2.0
//! The private owner retains the same ready preview used to create its claim.
use super::{
    claims::{BINDING_MISMATCH, Refusal, TurnKey},
    claude,
    protocol::{TurnKind, new_id},
};
use crate::contract::{
    workbench_admission::{
        AdmissionClaimSchema, WORKBENCH_SCOPE_CHANGED, WorkbenchAdmissionBinding,
        WorkbenchAdmissionClaim, WorkbenchEvidenceWarning, WorkbenchPublicationBinding,
        WorkbenchSnapshotWarning,
    },
    workbench_owner::WorkbenchPrepareTurn,
};
use airk_core::{
    combined_reads::QualifiedOrigin,
    identity::Incarnation,
    scoped_reads::SelectionOwnerKind,
    workbench_packet::{EvidenceOrigin, TurnOutcome, TurnRequest, TurnResult, freeze_turn},
    workbench_records::SnapshotStatus,
};
use std::{collections::BTreeMap, path::Path};

const MAX_PREVIEWS: usize = 32;

pub(super) fn binding(input: &WorkbenchPrepareTurn) -> Result<WorkbenchAdmissionBinding, Refusal> {
    let unavailable = "workbench_route_unavailable";
    let (adapter_version, destination) =
        claude::configured_route(&input.adapter_id).ok_or(unavailable)?;
    let executable = claude::configured_executable(&input.adapter_id).ok_or(unavailable)?;
    let requested = Path::new(&input.working_directory);
    if !requested.is_absolute() {
        return Err(BINDING_MISMATCH);
    }
    let directory = requested.canonicalize().map_err(|_| unavailable)?;
    if !directory.is_dir() {
        return Err(unavailable);
    }
    let working_directory = directory.to_str().ok_or(unavailable)?.to_owned();
    let executable = executable.to_str().ok_or(unavailable)?.to_owned();
    Ok(WorkbenchAdmissionBinding {
        adapter_id: input.adapter_id.clone(),
        adapter_version: adapter_version.into(),
        executable,
        destination: destination.into(),
        intended_write_folder: (input.turn_kind == TurnKind::Work)
            .then(|| working_directory.clone()),
        working_directory,
        history: input.history.clone(),
        turn_kind: input.turn_kind,
        effective_edit_mode: input.edit_mode,
        permission_revision: None,
    })
}

#[derive(Default)]
pub(super) struct Previews(BTreeMap<Incarnation, Ready>);

pub(super) enum Prepared {
    Held(Box<WorkbenchAdmissionClaim>),
    Warn(Vec<WorkbenchSnapshotWarning>),
}

struct Ready {
    selection: WorkbenchPublicationBinding,
    binding: WorkbenchAdmissionBinding,
    packet: TurnRequest,
    origins: Vec<QualifiedOrigin>,
}

fn context_selection(
    draft: &mut airk_core::workbench_packet::TurnDraft,
    ordinary: &TurnResult,
    root: Option<std::path::PathBuf>,
    instance: Option<Incarnation>,
) -> Option<airk_core::workbench_scoring::ContextSelection> {
    use airk_core::{
        service::{ControlMethod, ControlResponse},
        workbench_packet::{EvidenceEdit, detect_secret_text},
        workbench_scoring::{
            ContextCandidate, ContextScoring, ContextSelection, GteRoute, ReadRefusal, Request,
        },
    };
    let TurnOutcome::Ready { receipt, .. } = &ordinary.outcome else {
        return None;
    };
    if !draft.context_enabled {
        return None;
    }
    let prefix = GteRoute::MAX_PAIRS;
    let eligible = |row: &airk_core::workbench_packet::EvidenceDraft| {
        !row.pinned
            && !row.removed
            && matches!(row.edit, EvidenceEdit::Original)
            && matches!(row.origin, EvidenceOrigin::Screen(_))
            && detect_secret_text(&row.original_text).is_none()
    };
    let indices: Vec<_> = draft
        .evidence
        .iter()
        .enumerate()
        .filter_map(|(index, item)| eligible(item).then_some(index))
        .collect();
    if indices.len() < 2 {
        return None;
    }
    let candidates: Vec<_> = indices
        .iter()
        .take(prefix)
        .map(|&index| {
            let item = &draft.evidence[index];
            ContextCandidate {
                item_id: item.id,
                text: item.original_text.clone(),
            }
        })
        .collect();
    let request = Request::ScoreScreenContext {
        query: draft.prompt.clone(),
        ordinary_count: indices.len(),
        candidates,
    };
    let response = root.map(|root| {
        // Browser and editor owners share this path. The retained helper can
        // already be inside a Tokio runtime, so the synchronous client runs
        // on a separate thread under the same owner and deadline.
        std::thread::spawn(move || {
            let method = ControlMethod::WorkbenchScoring { request };
            let deadline = std::time::Instant::now() + airk_ipc::control::response_budget(&method);
            crate::service::request_fenced_until(
                &root,
                method,
                env!("CARGO_PKG_VERSION"),
                instance,
                Some(deadline),
            )
            .map_err(|_| {
                if std::time::Instant::now() >= deadline {
                    ReadRefusal::TimedOut
                } else {
                    ReadRefusal::Runtime
                }
            })
        })
        .join()
        .unwrap_or(Err(ReadRefusal::Runtime))
    });
    let mut scoring = match response {
        Some(Ok(ControlResponse::WorkbenchContextScoring {
            scoring: ContextScoring::Disabled,
        })) => return None,
        Some(Ok(ControlResponse::WorkbenchContextScoring { scoring })) => scoring,
        Some(Err(reason)) => ContextScoring::Ordinary { reason },
        _ => ContextScoring::Ordinary {
            reason: ReadRefusal::Runtime,
        },
    };
    // The scored prefix may stop early at the time limit (decision 86).
    if let ContextScoring::Scored {
        ranked_item_ids,
        ordinary_count,
        eligible_count,
        ..
    } = &scoring
        && (*ordinary_count != indices.len()
            || *eligible_count != indices.len().min(prefix)
            || ranked_item_ids.is_empty()
            || ranked_item_ids.len() > *eligible_count
            || !reorder_screen_prefix(
                &mut draft.evidence,
                &indices[..ranked_item_ids.len()],
                ranked_item_ids,
            ))
    {
        scoring = ContextScoring::Ordinary {
            reason: ReadRefusal::Runtime,
        };
    }
    Some(ContextSelection {
        scoring,
        ordinary_selected_item_ids: receipt.included_item_ids.clone(),
    })
}

fn reorder_screen_prefix(
    evidence: &mut [airk_core::workbench_packet::EvidenceDraft],
    prefix: &[usize],
    ranked: &[Incarnation],
) -> bool {
    if ranked.len() != prefix.len() {
        return false;
    }
    let mut rows: BTreeMap<_, _> = prefix
        .iter()
        .map(|&index| (evidence[index].id, evidence[index].clone()))
        .collect();
    let Some(ordered) = ranked
        .iter()
        .map(|id| rows.remove(id))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    for (&index, item) in prefix.iter().zip(ordered) {
        evidence[index] = item;
    }
    true
}

impl Previews {
    pub fn prepare(
        &mut self,
        mut input: WorkbenchPrepareTurn,
        binding: &WorkbenchAdmissionBinding,
        selection_owner: SelectionOwnerKind,
        transport: (Option<std::path::PathBuf>, Option<Incarnation>),
    ) -> Result<
        (
            TurnResult,
            Vec<WorkbenchEvidenceWarning>,
            Option<airk_core::workbench_scoring::ContextSelection>,
        ),
        Refusal,
    > {
        if input.conversation_id.as_bytes() == &[0; 16]
            || input.captured_scope.selection.owner != selection_owner
            || input.draft.read_scope_id != input.captured_scope.selection.scope_identity
            || input.draft.destination != binding.destination
        {
            return Err(BINDING_MISMATCH);
        }
        let selection = input.preview_binding.ok_or(BINDING_MISMATCH)?;
        if selection.scope != input.captured_scope || !selection.is_complete() {
            return Err(WORKBENCH_SCOPE_CHANGED);
        }
        let packet_id = new_id()?;
        let ordinary = freeze_turn(&input.draft, input.viewed_revision, packet_id);
        let scoring = context_selection(&mut input.draft, &ordinary, transport.0, transport.1);
        let result = if scoring.as_ref().is_some_and(|selection| {
            matches!(
                selection.scoring,
                airk_core::workbench_scoring::ContextScoring::Scored { .. }
            )
        }) {
            freeze_turn(&input.draft, input.viewed_revision, packet_id)
        } else {
            ordinary
        };
        let mut evidence_warnings = Vec::new();
        if let TurnOutcome::Ready { request, receipt } = &result.outcome {
            if self.0.len() >= MAX_PREVIEWS {
                return Err("workbench_admission_capacity");
            }
            let mut origins = Vec::new();
            request
                .validate_with_origins(|origin| {
                    let scope = &input.captured_scope;
                    if !scope.index_ids.contains(&origin.index_id)
                        || !origin
                            .project_ids
                            .iter()
                            .all(|id| scope.project_ids.contains(id))
                    {
                        return false;
                    }
                    if !origins.contains(origin) {
                        origins.push(origin.clone());
                    }
                    true
                })
                .map_err(|_| BINDING_MISMATCH)?;
            evidence_warnings = input
                .draft
                .evidence
                .iter()
                .filter_map(|item| {
                    let EvidenceOrigin::Source(origin) = &item.origin else {
                        return None;
                    };
                    if !receipt.included_item_ids.contains(&item.id) {
                        return None;
                    }
                    let status = selection.origin_status(origin);
                    (status != SnapshotStatus::Current).then_some(WorkbenchEvidenceWarning {
                        item_id: item.id,
                        status,
                    })
                })
                .collect();
            self.0.insert(
                input.conversation_id,
                Ready {
                    selection: *selection,
                    binding: binding.clone(),
                    packet: (**request).clone(),
                    origins,
                },
            );
        }
        Ok((result, evidence_warnings, scoring))
    }

    pub fn claim(
        &self,
        owner: Incarnation,
        (conversation, click): TurnKey,
        packet_id: Incarnation,
        preview_binding: Option<&WorkbenchPublicationBinding>,
        current_binding: Option<&WorkbenchPublicationBinding>,
        send_anyway: bool,
    ) -> Result<Prepared, Refusal> {
        let ready = self
            .0
            .get(&conversation)
            .filter(|ready| ready.packet.packet_id() == packet_id)
            .ok_or(BINDING_MISMATCH)?;
        let current = current_binding.ok_or(WORKBENCH_SCOPE_CHANGED)?;
        if preview_binding != Some(&ready.selection) {
            return Err(BINDING_MISMATCH);
        }
        let warnings = ready.selection.snapshot_warnings(current)?;
        if !warnings.is_empty() && !send_anyway {
            return Ok(Prepared::Warn(warnings));
        }
        Ok(Prepared::Held(Box::new(WorkbenchAdmissionClaim {
            schema: AdmissionClaimSchema::V1,
            claim_id: new_id()?,
            conversation_id: conversation,
            click_id: click,
            owner_generation: owner,
            packet: ready.packet.clone(),
            captured_scope: ready.selection.scope.clone(),
            current_scope: current.scope.clone(),
            qualified_origins: ready.origins.clone(),
            binding: ready.binding.clone(),
        })))
    }

    pub fn remove(&mut self, conversation: Incarnation) {
        self.0.remove(&conversation);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

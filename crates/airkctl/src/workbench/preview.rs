// SPDX-License-Identifier: Apache-2.0
//! The private owner retains the same ready preview used to create its claim.
use super::{
    claims::{BINDING_MISMATCH, Refusal},
    claude,
    protocol::{TurnKind, new_id},
};
use crate::contract::{
    workbench_admission::{
        AdmissionClaimSchema, WorkbenchAdmissionBinding, WorkbenchAdmissionClaim,
    },
    workbench_owner::WorkbenchPrepareTurn,
};
use airk_core::{
    combined_reads::{QualifiedOrigin, SelectedScopeObservation},
    identity::Incarnation,
    scoped_reads::SelectionOwnerKind,
    workbench_packet::{TurnOutcome, TurnRequest, TurnResult, freeze_turn},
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
    })
}

#[derive(Default)]
pub(super) struct Previews(BTreeMap<Incarnation, Ready>);

struct Ready {
    scope: SelectedScopeObservation,
    binding: WorkbenchAdmissionBinding,
    packet: TurnRequest,
    origins: Vec<QualifiedOrigin>,
}

impl Previews {
    pub fn prepare(
        &mut self,
        input: WorkbenchPrepareTurn,
        binding: &WorkbenchAdmissionBinding,
    ) -> Result<TurnResult, Refusal> {
        if input.conversation_id.as_bytes() == &[0; 16]
            || input.captured_scope.selection.owner != SelectionOwnerKind::Window
            || input.draft.read_scope_id != input.captured_scope.selection.scope_identity
            || input.draft.destination != binding.destination
        {
            return Err(BINDING_MISMATCH);
        }
        let result = freeze_turn(&input.draft, input.viewed_revision, new_id()?);
        if let TurnOutcome::Ready { request, .. } = &result.outcome {
            if self.0.len() >= MAX_PREVIEWS && !self.0.contains_key(&input.conversation_id) {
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
            self.0.insert(
                input.conversation_id,
                Ready {
                    scope: input.captured_scope,
                    binding: binding.clone(),
                    packet: (**request).clone(),
                    origins,
                },
            );
        } else {
            self.remove(input.conversation_id);
        }
        Ok(result)
    }

    pub fn claim(
        &self,
        owner: Incarnation,
        conversation: Incarnation,
        click: Incarnation,
        packet_id: Incarnation,
        scope: SelectedScopeObservation,
    ) -> Result<WorkbenchAdmissionClaim, Refusal> {
        let ready = self
            .0
            .get(&conversation)
            .filter(|ready| ready.packet.packet_id() == packet_id && ready.scope == scope)
            .ok_or(BINDING_MISMATCH)?;
        Ok(WorkbenchAdmissionClaim {
            schema: AdmissionClaimSchema::V1,
            claim_id: new_id()?,
            conversation_id: conversation,
            click_id: click,
            owner_generation: owner,
            packet: ready.packet.clone(),
            captured_scope: ready.scope.clone(),
            current_scope: scope,
            qualified_origins: ready.origins.clone(),
            binding: ready.binding.clone(),
        })
    }

    pub fn remove(&mut self, conversation: Incarnation) {
        self.0.remove(&conversation);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

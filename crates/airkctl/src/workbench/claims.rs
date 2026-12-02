// SPDX-License-Identifier: Apache-2.0
//! Single-owner custody for I2 native admission transfers.
use crate::contract::workbench_admission::{
    EditMode, MAX_CLAIM_TTL_MS, TurnKind, WorkbenchAdmissionClaim, native_claim_clock_ms,
};
use airk_core::{identity::Incarnation, scoped_reads::SelectionOwnerKind};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::{Duration, Instant},
};

pub(super) type TurnKey = (Incarnation, Incarnation);
pub(super) type Refusal = &'static str;
pub(super) const BINDING_MISMATCH: Refusal = "workbench_packet_binding_mismatch";
const MAX_CLAIMS: usize = 64;

#[derive(Default)]
pub(super) struct Claims {
    pending: BTreeMap<TurnKey, (Instant, WorkbenchAdmissionClaim)>,
    seen_claims: BTreeSet<Incarnation>,
    seen_clicks: BTreeSet<TurnKey>,
}

impl Claims {
    pub fn hold(
        &mut self,
        claim: WorkbenchAdmissionClaim,
        owner: Incarnation,
        expires_at_ms: u64,
        expires_owner: Option<Instant>,
        now: Instant,
        selection_owner: SelectionOwnerKind,
    ) -> Result<(), Refusal> {
        if claim.owner_generation != owner {
            return Err("workbench_owner_unverified");
        }
        let key = (claim.conversation_id, claim.click_id);
        let remaining = expires_at_ms
            .checked_sub(native_claim_clock_ms())
            .filter(|ttl| (1..=MAX_CLAIM_TTL_MS).contains(ttl))
            .ok_or(BINDING_MISMATCH)?;
        let expires = now + Duration::from_millis(remaining);
        let expires = expires_owner.map_or(expires, |owner| owner.min(expires));
        if now >= expires
            || self.seen_claims.contains(&claim.claim_id)
            || self.seen_clicks.contains(&key)
        {
            return Err(BINDING_MISMATCH);
        }
        if self.seen_claims.len() >= MAX_CLAIMS {
            return Err("workbench_admission_capacity");
        }
        validate(&claim, selection_owner)?;
        self.seen_claims.insert(claim.claim_id);
        self.seen_clicks.insert(key);
        self.pending.insert(key, (expires, claim));
        Ok(())
    }

    pub fn take(&mut self, key: TurnKey, now: Instant) -> Option<WorkbenchAdmissionClaim> {
        self.pending
            .remove(&key)
            .and_then(|(expires, claim)| (now < expires).then_some(claim))
    }

    pub fn expire(&mut self, now: Instant) {
        self.pending.retain(|_, (expires, _)| now < *expires);
    }

    pub fn scope_changed(&mut self, conversation: Incarnation) {
        self.pending.retain(|(bound, _), _| *bound != conversation);
    }

    pub fn close(&mut self) {
        self.pending.clear();
    }
}

fn validate(
    claim: &WorkbenchAdmissionClaim,
    selection_owner: SelectionOwnerKind,
) -> Result<(), Refusal> {
    let valid_ids = [claim.claim_id, claim.conversation_id, claim.click_id]
        .iter()
        .all(|id| id.as_bytes() != &[0; 16]);
    if !valid_ids
        || claim.captured_scope != claim.current_scope
        || claim.current_scope.selection.owner != selection_owner
        || claim.packet.read_scope_id() != claim.current_scope.selection.scope_identity
    {
        return Err(BINDING_MISMATCH);
    }
    let binding = &claim.binding;
    let valid_mode = (binding.turn_kind == TurnKind::ReadOnly)
        == (binding.effective_edit_mode == EditMode::ReadOnly);
    let write_folder =
        (binding.turn_kind == TurnKind::Work).then_some(binding.working_directory.as_str());
    if !valid_mode
        || binding.intended_write_folder.as_deref() != write_folder
        || !Path::new(&binding.working_directory).is_absolute()
        || claim.packet.destination() != binding.destination
    {
        return Err(BINDING_MISMATCH);
    }

    // Require exactly the native origins in first attachment order.
    let mut seen = 0;
    claim
        .packet
        .validate_with_origins(|origin| {
            if claim.qualified_origins[..seen].contains(origin) {
                return true;
            }
            if claim.qualified_origins.get(seen) == Some(origin)
                && claim.current_scope.index_ids.contains(&origin.index_id)
                && origin
                    .project_ids
                    .iter()
                    .all(|project| claim.current_scope.project_ids.contains(project))
            {
                seen += 1;
                return true;
            }
            false
        })
        .map_err(|_| BINDING_MISMATCH)?;
    if seen != claim.qualified_origins.len() {
        return Err(BINDING_MISMATCH);
    }
    Ok(())
}

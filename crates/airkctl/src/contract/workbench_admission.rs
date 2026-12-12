// SPDX-License-Identifier: Apache-2.0
//! I2 issuer and Windows clock over the shared native handoff types.
pub use airk_core::workbench_admission::*;
use airk_core::{
    combined_reads::SelectedScopeObservation, identity::Incarnation,
    scoped_reads::SelectionOwnerKind,
};
use std::collections::BTreeSet;

/// Native sender state owned by one I2 scope owner. Keep it across replacement
/// of the host, and invalidate pending grants under the caller's W4 lock.
pub struct WorkbenchAdmissionIssuer {
    host: Incarnation,
    transferred_claims: BTreeSet<Incarnation>,
    transferred_clicks: BTreeSet<(Incarnation, Incarnation)>,
}

impl WorkbenchAdmissionIssuer {
    pub fn new(host: Incarnation) -> Self {
        Self {
            host,
            transferred_claims: BTreeSet::new(),
            transferred_clicks: BTreeSet::new(),
        }
    }

    pub fn replace_host(&mut self, host: Incarnation) {
        self.host = host;
    }

    /// The caller supplies the currently authenticated W4 observation and its
    /// expiry while its selection is fenced. Reserve before writing any bytes.
    pub fn transfer(
        &mut self,
        mut claim: WorkbenchAdmissionClaim,
        current: &SelectedScopeObservation,
        now_ms: u64,
        expires_at_ms: u64,
    ) -> Result<WorkbenchAdmissionRequest, &'static str> {
        if claim.owner_generation != self.host {
            return Err("workbench_owner_unverified");
        }
        let click = (claim.conversation_id, claim.click_id);
        if current.selection.owner != SelectionOwnerKind::Window
            || claim.current_scope.selection.owner != SelectionOwnerKind::Window
            || current != &claim.captured_scope
            || current.selection.scope_identity != claim.packet.read_scope_id()
            || !expires_at_ms
                .checked_sub(now_ms)
                .is_some_and(|ttl| (1..=MAX_CLAIM_TTL_MS).contains(&ttl))
            || self.transferred_claims.contains(&claim.claim_id)
            || self.transferred_clicks.contains(&click)
        {
            return Err("workbench_packet_binding_mismatch");
        }
        if self.transferred_claims.len() >= 64 {
            return Err("workbench_admission_capacity");
        }
        self.transferred_claims.insert(claim.claim_id);
        self.transferred_clicks.insert(click);
        claim.current_scope = current.clone();
        Ok(WorkbenchAdmissionRequest {
            workbench_admission_claim: WorkbenchAdmissionControl::Transfer {
                claim: Box::new(claim),
                expires_at_ms,
            },
        })
    }

    pub fn scope_changed(&self, conversation_id: Incarnation) -> WorkbenchAdmissionRequest {
        WorkbenchAdmissionRequest {
            workbench_admission_claim: WorkbenchAdmissionControl::ScopeChanged {
                owner_generation: self.host,
                conversation_id,
            },
        }
    }
}

/// A same-boot monotonic clock shared by native peers.
#[cfg(windows)]
pub fn native_claim_clock_ms() -> u64 {
    // SAFETY: this system clock query has no arguments or ownership transfer.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn native_claim_clock_ms() -> u64 {
    airk_process::monotonic::now_ns().map_or(u64::MAX, |ns| ns / 1_000_000)
}

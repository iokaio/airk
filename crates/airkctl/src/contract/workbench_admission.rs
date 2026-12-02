// SPDX-License-Identifier: Apache-2.0
//! Native I2 handoff. These frames are separate from the renderer's SessionMethod.
use airk_core::{
    combined_reads::{QualifiedOrigin, SelectedScopeObservation},
    identity::Incarnation,
    scoped_reads::SelectionOwnerKind,
    workbench_packet::TurnRequest,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_CLAIM_TTL_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnKind {
    Work,
    ReadOnly,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditMode {
    Automatic,
    AskBeforeEditing,
    ReadOnly,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum History {
    Fresh,
    Resume { vendor_session_id: String },
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
pub enum AdmissionClaimSchema {
    #[serde(rename = "airk.workbench.admission-claim/1")]
    V1,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAdmissionClaim {
    pub schema: AdmissionClaimSchema,
    pub claim_id: Incarnation,
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
    pub owner_generation: Incarnation,
    pub packet: TurnRequest,
    pub captured_scope: SelectedScopeObservation,
    pub current_scope: SelectedScopeObservation,
    pub qualified_origins: Vec<QualifiedOrigin>,
    pub binding: WorkbenchAdmissionBinding,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAdmissionBinding {
    pub adapter_id: String,
    pub adapter_version: String,
    pub executable: String,
    pub destination: String,
    pub working_directory: String,
    #[serde(deserialize_with = "required_nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub intended_write_folder: Option<String>,
    pub history: History,
    pub turn_kind: TurnKind,
    pub effective_edit_mode: EditMode,
}

fn nullable_schema<T: JsonSchema>(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    generator.subschema_for::<Option<T>>()
}

fn required_nullable<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<String>, D::Error> {
    Option::deserialize(input)
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchAdmissionControl {
    Transfer {
        claim: Box<WorkbenchAdmissionClaim>,
        expires_at_ms: u64,
    },
    Prepared {
        conversation_id: Incarnation,
        click_id: Incarnation,
        packet_id: Incarnation,
        current_scope: Box<SelectedScopeObservation>,
    },
    ScopeChanged {
        owner_generation: Incarnation,
        conversation_id: Incarnation,
    },
}

/// The private request variant carried within the Workbench owner frame.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAdmissionRequest {
    pub workbench_admission_claim: WorkbenchAdmissionControl,
}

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

/// A same-boot monotonic clock shared by Windows native peers.
#[cfg(windows)]
pub fn native_claim_clock_ms() -> u64 {
    // SAFETY: this system clock query has no arguments or ownership transfer.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

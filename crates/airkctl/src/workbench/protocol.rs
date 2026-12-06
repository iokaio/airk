// SPDX-License-Identifier: Apache-2.0
pub(super) use crate::contract::{
    workbench_admission::{EditMode, History, TurnKind},
    workbench_owner::{
        WorkbenchOwnerKind as OwnerKind, WorkbenchOwnerRequest as Request,
        WorkbenchOwnerRequestFrame as RequestFrame, WorkbenchSendTurn as SendTurn,
    },
};
use airk_core::identity::{Incarnation, Sha256Digest};
pub(super) use airk_core::service_events::workbench_lifecycle::WorkbenchTurnCursor as Cursor;
use serde::Serialize;

pub(super) const OWNER_PROTOCOL: u32 = 1;
pub(super) const OWNER_LEASE_MS: u64 = 30_000;

pub(super) fn new_id() -> Result<Incarnation, &'static str> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "workbench_admission_unavailable")?;
    Ok(Incarnation::from_bytes(bytes))
}

#[derive(Clone, Serialize)]
pub(super) struct Receipt {
    pub owner_id: Incarnation,
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
    pub process_owner_id: Incarnation,
    pub adapter_id: String,
    pub packet_id: Incarnation,
    pub packet_sha256: Sha256Digest,
    pub intended_write_folder: Option<String>,
    pub read_scope_id: Sha256Digest,
    pub executable: String,
    pub adapter_version: String,
    pub destination: String,
    pub effective_edit_mode: EditMode,
    pub history: History,
    pub turn_kind: TurnKind,
    pub allow_subagents: bool,
    pub child_limit: u32,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Admitted,
    Acknowledged,
    Streaming,
    WaitingForApproval,
    Terminal,
    Uncertain,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Terminal {
    Completed,
    Failed,
    Cancelled,
    Refused,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Uncertain {
    VendorAckMissing,
    VendorCompletionMissing,
    OwnerLostAfterFence,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum StopStatus {
    NotStarted,
    Running,
    Stopping,
    Stopped,
    StopUnconfirmed,
}

#[derive(Clone, Serialize)]
pub(super) struct TurnSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_failure:
        Option<airk_core::service_events::workbench_lifecycle::WorkbenchAgentFailure>,
    pub receipt: Receipt,
    pub phase: Phase,
    pub vendor_session_id: Option<String>,
    pub vendor_turn_id: Option<String>,
    pub terminal_kind: Option<Terminal>,
    pub uncertain_reason: Option<Uncertain>,
    pub stop_status: StopStatus,
}

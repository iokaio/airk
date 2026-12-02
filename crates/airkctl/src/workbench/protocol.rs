// SPDX-License-Identifier: Apache-2.0
use airk_core::identity::{Incarnation, Sha256Digest};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

pub(super) const OWNER_PROTOCOL: u32 = 1;
pub(super) const OWNER_LEASE_MS: u64 = 30_000;

pub(super) fn new_id() -> Result<Incarnation, &'static str> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "workbench_admission_unavailable")?;
    Ok(Incarnation::from_bytes(bytes))
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum OwnerKind {
    BrowserPage,
    VscodePanel,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum TurnKind {
    Work,
    ReadOnly,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum EditMode {
    Automatic,
    AskBeforeEditing,
    ReadOnly,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum History {
    Fresh,
    Resume { vendor_session_id: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RequestFrame {
    pub id: Incarnation,
    pub request: Box<RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Request {
    Hello {
        protocol: u32,
        owner_kind: OwnerKind,
    },
    RenewOwner {},
    Send(Box<SendTurn>),
    Read {
        conversation_id: Incarnation,
        click_id: Incarnation,
        cursor: Option<Cursor>,
    },
    DecidePermission {
        conversation_id: Incarnation,
        click_id: Incarnation,
        permission_id: Incarnation,
        choice_id: String,
    },
    Stop {
        conversation_id: Incarnation,
        click_id: Incarnation,
        child_id: Option<Incarnation>,
    },
    CloseOwner {},
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SendTurn {
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
    pub packet: Box<RawValue>,
    pub adapter_id: String,
    pub history: History,
    pub turn_kind: TurnKind,
    pub edit_mode: EditMode,
    pub allow_subagents: bool,
}

impl SendTurn {
    pub fn same_binding(&self, other: &Self) -> bool {
        self.packet.get() == other.packet.get()
            && self.adapter_id == other.adapter_id
            && self.history == other.history
            && self.turn_kind == other.turn_kind
            && self.edit_mode == other.edit_mode
            && self.allow_subagents == other.allow_subagents
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    pub owner_id: Incarnation,
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
    pub sequence: u32,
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
    pub receipt: Receipt,
    pub phase: Phase,
    pub vendor_session_id: Option<String>,
    pub vendor_turn_id: Option<String>,
    pub terminal_kind: Option<Terminal>,
    pub uncertain_reason: Option<Uncertain>,
    pub stop_status: StopStatus,
}

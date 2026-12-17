// SPDX-License-Identifier: Apache-2.0
//! Shared wire types for the approved 1C owner events and snapshots.
pub use crate::workbench_records::{WorkbenchAgentFailureReason, WorkbenchPermissionResolution};
use crate::{
    identity::{Incarnation, Sha256Digest},
    workbench_records::AgentDecisionChoice,
};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize};

pub(super) fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

pub(super) fn sha256_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "string", "pattern": "^[0-9a-f]{64}$"})
}

pub(super) fn nullable_schema<T: JsonSchema>(
    generator: &mut schemars::SchemaGenerator,
) -> schemars::Schema {
    generator.subschema_for::<Option<T>>()
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTurnCursor {
    #[schemars(with = "String")]
    pub owner_id: Incarnation,
    #[schemars(with = "String")]
    pub conversation_id: Incarnation,
    #[schemars(with = "String")]
    pub click_id: Incarnation,
    pub sequence: u32,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchOwnerEvent {
    Turn {
        cursor: WorkbenchTurnCursor,
        turn: Box<WorkbenchTurnSnapshot>,
    },
    Output {
        cursor: WorkbenchTurnCursor,
        text: String,
    },
    PermissionRequest {
        cursor: WorkbenchTurnCursor,
        #[schemars(with = "String")]
        permission_id: Incarnation,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<String>")]
        child_id: Option<Incarnation>,
        action: String,
        options: Vec<WorkbenchPermissionOption>,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<String>")]
        target_path: Option<String>,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<String>")]
        target_root: Option<String>,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<bool>")]
        outside_write_root: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        review: Option<WorkbenchProposedChange>,
    },
    PermissionResolved {
        cursor: WorkbenchTurnCursor,
        #[schemars(with = "String")]
        permission_id: Incarnation,
        resolution: WorkbenchPermissionResolution,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        choice_id: Option<AgentDecisionChoice>,
    },
    Child {
        cursor: WorkbenchTurnCursor,
        child: WorkbenchChildSnapshot,
    },
}

impl WorkbenchOwnerEvent {
    pub fn cursor(&self) -> &WorkbenchTurnCursor {
        match self {
            Self::Turn { cursor, .. }
            | Self::Output { cursor, .. }
            | Self::PermissionRequest { cursor, .. }
            | Self::PermissionResolved { cursor, .. }
            | Self::Child { cursor, .. } => cursor,
        }
    }
}

/// Exact text offered by the agent for this live permission. It is never recorded.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchProposedChange {
    pub sections: Vec<WorkbenchChangeSection>,
    pub shown_bytes: u32,
    pub total_bytes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Box<WorkbenchChangeFiles>>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchChangeFiles {
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchChangeSection {
    pub label: WorkbenchChangeLabel,
    pub text: String,
    /// Index into the live proposal's file list for a multi-file patch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_index: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchChangeLabel {
    Before,
    After,
    Content,
    Patch,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPermissionOption {
    pub choice_id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAgentFailure {
    pub reason: WorkbenchAgentFailureReason,
    pub message: String,
    pub recovery: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Ordered recovery steps for the user, already screened for display.
    /// `recovery` carries the same steps as one line for older readers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    /// Display-only command for the first step. Workbench never runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

impl WorkbenchAgentFailure {
    /// The canonical text rendering of the recovery: one numbered line per
    /// step, with the command on its own indented line after the first step.
    /// Without steps, the recovery text is the only line.
    pub fn recovery_lines(&self) -> Vec<String> {
        if self.steps.is_empty() {
            return vec![self.recovery.clone()];
        }
        let mut lines = Vec::with_capacity(self.steps.len() + 1);
        for (index, step) in self.steps.iter().enumerate() {
            lines.push(format!("{}. {step}", index + 1));
            if index == 0
                && let Some(command) = &self.command
            {
                lines.push(format!("   {command}"));
            }
        }
        lines
    }
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTurnSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_failure: Option<WorkbenchAgentFailure>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snapshot_warnings: Vec<crate::workbench_admission::WorkbenchSnapshotWarning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording_address: Option<WorkbenchRecordingAddress>,
    pub receipt: WorkbenchTurnReceipt,
    pub phase: WorkbenchTurnPhase,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub vendor_session_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub vendor_turn_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkbenchTerminalKind>")]
    pub terminal_kind: Option<WorkbenchTerminalKind>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkbenchUncertainReason>")]
    pub uncertain_reason: Option<WorkbenchUncertainReason>,
    pub stop_status: WorkbenchStopStatus,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchRecordingAddress {
    pub index_id: crate::index_catalog::IndexId,
    pub session_id: crate::workbench_records::WorkbenchId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub write_folder_outside_project: bool,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTurnReceipt {
    #[schemars(with = "String")]
    pub owner_id: Incarnation,
    #[schemars(with = "String")]
    pub conversation_id: Incarnation,
    #[schemars(with = "String")]
    pub click_id: Incarnation,
    #[schemars(with = "String")]
    pub process_owner_id: Incarnation,
    pub adapter_id: String,
    #[schemars(with = "String")]
    pub packet_id: Incarnation,
    #[schemars(schema_with = "sha256_schema")]
    pub packet_sha256: Sha256Digest,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub intended_write_folder: Option<String>,
    #[schemars(schema_with = "sha256_schema")]
    pub read_scope_id: Sha256Digest,
    pub executable: String,
    pub adapter_version: String,
    pub destination: String,
    pub effective_edit_mode: WorkbenchEditMode,
    pub history: WorkbenchTurnHistory,
    pub turn_kind: WorkbenchTurnKind,
    pub allow_subagents: bool,
    pub child_limit: u32,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchChildSnapshot {
    #[schemars(with = "String")]
    pub child_id: Incarnation,
    #[schemars(with = "String")]
    pub child_request_id: Incarnation,
    #[schemars(with = "String")]
    pub parent_click_id: Incarnation,
    #[schemars(with = "String")]
    pub parent_process_owner_id: Incarnation,
    #[schemars(with = "String")]
    pub process_owner_id: Incarnation,
    pub adapter_id: String,
    pub phase: WorkbenchTurnPhase,
    pub stop_status: WorkbenchStopStatus,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub vendor_session_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub vendor_turn_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkbenchTerminalKind>")]
    pub terminal_kind: Option<WorkbenchTerminalKind>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkbenchUncertainReason>")]
    pub uncertain_reason: Option<WorkbenchUncertainReason>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchTurnHistory {
    Fresh {},
    Resume { vendor_session_id: String },
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchTurnPhase {
    Admitted,
    Acknowledged,
    Streaming,
    WaitingForApproval,
    Terminal,
    Uncertain,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchTerminalKind {
    Completed,
    Failed,
    Cancelled,
    Refused,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchUncertainReason {
    VendorAckMissing,
    VendorCompletionMissing,
    OwnerLostAfterFence,
    RestartOutcomeUnknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchStopStatus {
    NotStarted,
    Running,
    Stopping,
    Stopped,
    StopUnconfirmed,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchEditMode {
    FullAccess,
    Automatic,
    AskBeforeEditing,
    ReadOnly,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchTurnKind {
    Work,
    ReadOnly,
}

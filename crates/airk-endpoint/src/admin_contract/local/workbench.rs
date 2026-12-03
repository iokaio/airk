// SPDX-License-Identifier: Apache-2.0
//! Scoped browser requests. Native scope, claims and Send packets are private.
pub mod feedback;
use crate::admin_contract::AdminCode;
use airk_core::{
    identity::Incarnation,
    service::WindowScopeSelection,
    service_events::workbench_lifecycle::{WorkbenchStopStatus, WorkbenchTurnPhase},
    workbench_admission::{EditMode, History, TurnKind},
    workbench_packet::{BlockReason, Omission, PacketReceipt, TurnDraft, TurnOutcome},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrowserPrepareTurn {
    pub selection: WindowScopeSelection,
    pub conversation_id: Incarnation,
    pub draft: TurnDraft,
    pub viewed_revision: Incarnation,
    pub adapter_id: String,
    pub working_directory: String,
    pub history: History,
    pub turn_kind: TurnKind,
    pub edit_mode: EditMode,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrowserConfirmTurn {
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrowserTurnAddress {
    pub owner_generation: Incarnation,
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
}

pub const PERMISSION_DECISION_OPERATION: &str = "workbench.permission.decide";

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrowserPermissionDecision {
    pub owner_generation: Incarnation,
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
    pub permission_id: Incarnation,
    pub choice_id: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BrowserPermissionOutcome {
    PermissionRelayed { permission_id: Incarnation },
}

#[derive(Serialize, JsonSchema)]
pub struct BrowserPreview {
    pub owner_generation: Incarnation,
    pub click_id: Option<Incarnation>,
    pub binding: BrowserPreviewBinding,
    pub outcome: BrowserPreviewOutcome,
}

#[derive(Serialize, JsonSchema)]
pub struct BrowserPreviewBinding {
    pub adapter_id: String,
    pub adapter_version: String,
    pub destination: String,
    pub working_directory: String,
    pub intended_write_folder: Option<String>,
    pub turn_kind: TurnKind,
    pub effective_edit_mode: EditMode,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BrowserPreviewOutcome {
    Ready {
        receipt: PacketReceipt,
        attachment_utf8: String,
    },
    Blocked {
        reason: BlockReason,
        pin_ids: Vec<Incarnation>,
        required_bytes: Option<u32>,
        attachment_budget_bytes: Option<u32>,
        omissions: Vec<Omission>,
    },
}

impl From<TurnOutcome> for BrowserPreviewOutcome {
    fn from(outcome: TurnOutcome) -> Self {
        match outcome {
            TurnOutcome::Ready { request, receipt } => Self::Ready {
                attachment_utf8: request.into_attachment_text(),
                receipt,
            },
            TurnOutcome::Blocked {
                reason,
                pin_ids,
                required_bytes,
                attachment_budget_bytes,
                omissions,
            } => Self::Blocked {
                reason,
                pin_ids,
                required_bytes,
                attachment_budget_bytes,
                omissions,
            },
        }
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BrowserTurnConfirmation {
    Turn {
        phase: WorkbenchTurnPhase,
        stop_status: WorkbenchStopStatus,
    },
    Refused {
        code: &'static str,
    },
    Unknown,
}

pub const RECIPE_OPERATION: &str = "workbench.record.recipe";

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrowserRecipeRequest {
    pub selection: WindowScopeSelection,
    pub request: airk_core::workbench_records::RecipeMutation,
}

pub enum BrowserWorkbenchCall {
    Capabilities,
    Scope(WindowScopeSelection),
    Recipe(Box<BrowserRecipeRequest>),
    Prepare(Box<BrowserPrepareTurn>),
    Confirm(BrowserConfirmTurn),
    Read(BrowserTurnAddress),
    Stop(BrowserTurnAddress),
    DecidePermission(BrowserPermissionDecision),
    Feedback(feedback::BrowserFeedbackRequest),
    ScoringReview,
    ScoringDownload(airk_core::workbench_owner::WorkbenchScoringConfirmation),
}

#[cfg(test)]
mod tests;

pub fn decode(operation: &str, body: &[u8]) -> Result<BrowserWorkbenchCall, AdminCode> {
    if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(AdminCode::AdminMalformedRequest);
    }
    fn closed<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, AdminCode> {
        serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)
    }
    match operation {
        "workbench.capabilities" if closed::<serde_json::Value>(body)? == serde_json::json!({}) => {
            Ok(BrowserWorkbenchCall::Capabilities)
        }
        "workbench.capabilities" => Err(AdminCode::AdminMalformedRequest),
        "workbench.scope" => closed(body).map(BrowserWorkbenchCall::Scope),
        RECIPE_OPERATION => {
            airk_core::workbench_records::require_unique_json_keys(body)
                .map_err(|_| AdminCode::AdminMalformedRequest)?;
            closed(body).map(BrowserWorkbenchCall::Recipe)
        }
        "workbench.prepare_turn" => closed(body).map(BrowserWorkbenchCall::Prepare),
        "workbench.admission.claim" => closed(body).map(BrowserWorkbenchCall::Confirm),
        "workbench.turn.read" => closed(body).map(BrowserWorkbenchCall::Read),
        "workbench.turn.stop" => closed(body).map(BrowserWorkbenchCall::Stop),
        "workbench.feedback" => closed(body).map(BrowserWorkbenchCall::Feedback),
        "workbench.scoring.review"
            if closed::<serde_json::Value>(body)? == serde_json::json!({}) =>
        {
            Ok(BrowserWorkbenchCall::ScoringReview)
        }
        "workbench.scoring.review" => Err(AdminCode::AdminMalformedRequest),
        "workbench.scoring.download" => closed(body).map(BrowserWorkbenchCall::ScoringDownload),
        PERMISSION_DECISION_OPERATION => closed(body).map(BrowserWorkbenchCall::DecidePermission),
        _ => Err(AdminCode::AdminOperationUnknown),
    }
}

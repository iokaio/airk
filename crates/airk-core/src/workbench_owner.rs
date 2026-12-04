// SPDX-License-Identifier: Apache-2.0
//! Workbench lifecycle protocol carried only by the private native owner.
use super::workbench_admission::{
    EditMode, History, TurnKind, WorkbenchAdmissionBinding, WorkbenchAdmissionControl,
    WorkbenchEvidenceWarning, WorkbenchPublicationBinding,
};
use crate::{
    agent_assist::settings::workbench_permissions::{
        PermissionQuery, PermissionReview, PermissionUpdate,
    },
    combined_reads::SelectedScopeObservation,
    identity::Incarnation,
    service_events::workbench_lifecycle::{
        WorkbenchChildSnapshot, WorkbenchOwnerEvent, WorkbenchTurnCursor, WorkbenchTurnSnapshot,
    },
    workbench_packet::{SecretRule, TurnDraft, TurnRequest, TurnResult},
    workbench_skills::{AgentSkillInventory, SkillChange, SkillFailure},
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchOwnerRequestFrame {
    pub id: Incarnation,
    // Keep the frame ID available even if the body needs a typed refusal.
    #[schemars(with = "WorkbenchOwnerRequest")]
    pub request: Box<RawValue>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchOwnerKind {
    BrowserPage,
    VscodePanel,
    TerminalConsole,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchOwnerRequest {
    Hello {
        protocol: u32,
        owner_kind: WorkbenchOwnerKind,
    },
    RenewOwner {},
    Capabilities {},
    ReviewSkills {
        agent: crate::agent_assist::settings::workbench_permissions::AgentCli,
    },
    ChangeSkill(SkillChange),
    ReviewPermission(PermissionQuery),
    UpdatePermission(PermissionUpdate),
    PrepareTurn(Box<WorkbenchPrepareTurn>),
    WorkbenchAdmissionClaim(Box<WorkbenchAdmissionControl>),
    Send(Box<WorkbenchSendTurn>),
    Read {
        conversation_id: Incarnation,
        click_id: Incarnation,
        #[serde(skip_serializing_if = "Option::is_none")]
        cursor: Option<WorkbenchTurnCursor>,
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
        #[serde(skip_serializing_if = "Option::is_none")]
        child_id: Option<Incarnation>,
    },
    ScoringReview {},
    ScoringDownload(WorkbenchScoringConfirmation),
    ProjectDisposition {
        #[schemars(with = "String")]
        project: crate::index_catalog::QueryProjectId,
        request: Box<crate::workbench_records::ProjectDispositionRequest>,
    },
    FeedbackPrepare(Box<WorkbenchFeedbackDraft>),
    FeedbackSubmit(Box<WorkbenchFeedbackSubmit>),
    FeedbackDiscard {},
    FeedbackForm {},
    FeedbackRequestReview {
        review_id: Incarnation,
    },
    FeedbackStatus {
        review_id: Incarnation,
    },
    CloseOwner {},
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchScoringConfirmation {
    pub profile_id: String,
    pub confirmed: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPrepareTurn {
    pub conversation_id: Incarnation,
    pub draft: TurnDraft,
    pub viewed_revision: Incarnation,
    pub captured_scope: SelectedScopeObservation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_binding: Option<Box<WorkbenchPublicationBinding>>,
    pub adapter_id: String,
    pub working_directory: String,
    pub history: History,
    pub turn_kind: TurnKind,
    pub edit_mode: EditMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_revision: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchSendTurn {
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
    #[schemars(with = "TurnRequest")]
    pub packet: Box<RawValue>,
    pub adapter_id: String,
    pub history: History,
    pub turn_kind: TurnKind,
    pub edit_mode: EditMode,
    pub allow_subagents: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchFeedbackKind {
    Bug,
    Feature,
    Feedback,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackField {
    pub label: String,
    pub required: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackKindForm {
    pub kind: WorkbenchFeedbackKind,
    pub title: String,
    pub fields: Vec<WorkbenchFeedbackField>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackForm {
    pub destination: String,
    pub notice: String,
    pub kinds: Vec<WorkbenchFeedbackKindForm>,
    pub title_limit: u64,
    pub field_limit: u64,
    pub body_limit: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackDraft {
    pub kind: WorkbenchFeedbackKind,
    pub title: String,
    pub fields: Vec<String>,
    pub include_diagnostics: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackSubmit {
    pub review_id: Incarnation,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub duplicate_risk_digest: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackRedaction {
    pub field: String,
    pub rule: SecretRule,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackReview {
    pub review_id: Incarnation,
    pub kind: WorkbenchFeedbackKind,
    pub destination: String,
    pub notice: String,
    pub title: String,
    pub body: String,
    pub title_bytes: u64,
    pub body_bytes: u64,
    pub review_sha256: String,
    pub redactions: Vec<WorkbenchFeedbackRedaction>,
    pub tracker_url: String,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub prefill_url: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackResult {
    pub status: String,
    pub message: String,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub issue_url: Option<String>,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchFeedbackHandoff {
    pub tracker_url: String,
    pub prefilled_url: Option<String>,
}

impl WorkbenchSendTurn {
    pub fn same_binding(&self, other: &Self) -> bool {
        self.packet.get() == other.packet.get()
            && self.adapter_id == other.adapter_id
            && self.history == other.history
            && self.turn_kind == other.turn_kind
            && self.edit_mode == other.edit_mode
            && self.allow_subagents == other.allow_subagents
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchBilling {
    Unknown,
}

fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(input)
}

fn nullable_schema<T: JsonSchema>(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    generator.subschema_for::<Option<T>>()
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchClientCapability {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<PermissionReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor_version: Option<String>,
    pub adapter_id: String,
    pub adapter_version: String,
    pub destination: String,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub executable: Option<String>,
    pub available: bool,
    pub edit_modes: Vec<EditMode>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub status_label: Option<String>,
    pub write_root_enforced: bool,
    pub children_available: bool,
    pub billing: WorkbenchBilling,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchOwnerReply {
    pub id: Incarnation,
    pub outcome: WorkbenchOwnerOutcome,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchOwnerEventFrame {
    pub event: WorkbenchOwnerEvent,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum WorkbenchOwnerOutputFrame {
    Reply(WorkbenchOwnerReply),
    Event(WorkbenchOwnerEventFrame),
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchOwnerOutcome {
    Hello {
        protocol: u32,
        owner_id: Incarnation,
        lease_ms: u64,
    },
    OwnerRenewed {
        lease_ms: u64,
    },
    Capabilities {
        clients: Vec<WorkbenchClientCapability>,
    },
    SkillRefused {
        skill_error: SkillFailure,
    },
    SkillsReviewed {
        inventory: AgentSkillInventory,
    },
    PermissionReviewed {
        review: PermissionReview,
    },
    ProjectDisposition {
        result: Box<crate::workbench_records::ProjectDispositionOutcome>,
    },
    TurnPrepared {
        result: Box<TurnResult>,
        binding: Box<WorkbenchAdmissionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_binding: Option<Box<WorkbenchPublicationBinding>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        evidence_warnings: Vec<WorkbenchEvidenceWarning>,
        billing: WorkbenchBilling,
    },
    WorkbenchAdmissionHeld {},
    SnapshotWarning {
        sources: Vec<crate::workbench_admission::WorkbenchSnapshotWarning>,
    },
    WorkbenchAdmissionRevoked {},
    Turn {
        turn: Box<WorkbenchTurnSnapshot>,
    },
    TurnRead {
        turn: Box<WorkbenchTurnSnapshot>,
        events: Vec<WorkbenchOwnerEvent>,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<WorkbenchTurnCursor>")]
        next_cursor: Option<WorkbenchTurnCursor>,
        gap: bool,
    },
    PermissionRelayed {
        permission_id: Incarnation,
    },
    Child {
        child: Box<WorkbenchChildSnapshot>,
    },
    ScoringReviewed {
        download: crate::workbench_scoring::DownloadOffer,
    },
    ScoringStarted {},
    FeedbackPrepared {
        review: Box<WorkbenchFeedbackReview>,
    },
    FeedbackDiscarded {},
    FeedbackForm {
        form: Box<WorkbenchFeedbackForm>,
    },
    FeedbackReviewPending {
        review_id: Incarnation,
    },
    FeedbackReviewFinished {
        review_id: Incarnation,
        result: Box<WorkbenchFeedbackResult>,
        handoff: Option<WorkbenchFeedbackHandoff>,
    },
    FeedbackSubmitted {
        result: Box<WorkbenchFeedbackResult>,
    },
    OwnerClosed {},
    Refused {
        code: String,
        retryable: bool,
    },
}

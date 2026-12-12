// SPDX-License-Identifier: Apache-2.0
//! The project helper owns review data and interactive posting authority.
use airk_core::{
    identity::Incarnation,
    workbench_owner::{
        WorkbenchFeedbackDraft, WorkbenchFeedbackHandoff, WorkbenchFeedbackKind,
        WorkbenchFeedbackKindForm, WorkbenchFeedbackRedaction, WorkbenchOwnerOutcome,
        WorkbenchOwnerRequest,
    },
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum BrowserFeedbackRequest {
    Form {},
    Prepare {
        owner_generation: Incarnation,
        kind: WorkbenchFeedbackKind,
        title: String,
        fields: Vec<String>,
        include_diagnostics: bool,
    },
    RequestReview {
        owner_generation: Incarnation,
        review_id: Incarnation,
    },
    Status {
        owner_generation: Incarnation,
        review_id: Incarnation,
    },
}

impl BrowserFeedbackRequest {
    pub fn generation(&self) -> Option<Incarnation> {
        match self {
            Self::Form {} => None,
            Self::Prepare {
                owner_generation, ..
            }
            | Self::RequestReview {
                owner_generation, ..
            }
            | Self::Status {
                owner_generation, ..
            } => Some(*owner_generation),
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum BrowserFeedbackResult {
    Form {
        owner_generation: Incarnation,
        report_types: Vec<WorkbenchFeedbackKindForm>,
        title_limit: u64,
        field_limit: u64,
    },
    Prepared {
        owner_generation: Incarnation,
        review_id: Incarnation,
        notice: String,
        destination: String,
        title: String,
        body: String,
        redactions: Vec<WorkbenchFeedbackRedaction>,
    },
    Pending {
        review_id: Incarnation,
    },
    Finished {
        review_id: Incarnation,
        outcome: String,
        message: String,
        issue_url: Option<String>,
        handoff: Option<WorkbenchFeedbackHandoff>,
    },
}

impl BrowserFeedbackRequest {
    pub fn into_owner(self) -> WorkbenchOwnerRequest {
        match self {
            Self::Form {} => WorkbenchOwnerRequest::FeedbackForm {},
            Self::Prepare {
                kind,
                title,
                fields,
                include_diagnostics,
                ..
            } => WorkbenchOwnerRequest::FeedbackPrepare(Box::new(WorkbenchFeedbackDraft {
                kind,
                title,
                fields,
                include_diagnostics,
            })),
            Self::RequestReview { review_id, .. } => {
                WorkbenchOwnerRequest::FeedbackRequestReview { review_id }
            }
            Self::Status { review_id, .. } => WorkbenchOwnerRequest::FeedbackStatus { review_id },
        }
    }
}

impl BrowserFeedbackResult {
    pub fn from_owner(
        owner_generation: Incarnation,
        reply: WorkbenchOwnerOutcome,
    ) -> Result<Self, &'static str> {
        match reply {
            WorkbenchOwnerOutcome::FeedbackForm { form } => Ok(Self::Form {
                owner_generation,
                report_types: form.kinds,
                title_limit: form.title_limit,
                field_limit: form.field_limit,
            }),
            WorkbenchOwnerOutcome::FeedbackPrepared { review } => Ok(Self::Prepared {
                owner_generation,
                review_id: review.review_id,
                notice: review.notice,
                destination: format!("https://{}", review.destination),
                title: review.title,
                body: review.body,
                redactions: review.redactions,
            }),
            WorkbenchOwnerOutcome::FeedbackReviewPending { review_id } => {
                Ok(Self::Pending { review_id })
            }
            WorkbenchOwnerOutcome::FeedbackReviewFinished {
                review_id,
                result,
                handoff,
            } => Ok(Self::Finished {
                review_id,
                outcome: result.status,
                message: result.message,
                issue_url: result.issue_url,
                handoff,
            }),
            WorkbenchOwnerOutcome::Refused { code, .. } => Err(match code.as_str() {
                "feedback_invalid" => "feedback_field_invalid",
                "feedback_review_stale" => "feedback_review_stale",
                "feedback_redacted" => "feedback_redacted",
                "feedback_review_busy" => "feedback_review_busy",
                "feedback_interactive_required" => "feedback_interactive_required",
                "feedback_tracker_unconfigured" => "feedback_tracker_unconfigured",
                _ => "feedback_unavailable",
            }),
            _ => Err("feedback_unavailable"),
        }
    }
}

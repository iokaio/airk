// SPDX-License-Identifier: Apache-2.0
//! Project disposition requests shared by the installed owner and browser.
use super::{
    Capture, Disposition, ExcerptState, RecordReference, Retention, SourceLocator, WorkbenchId,
};
use crate::{index_catalog::IndexId, service::WindowScopeSelection};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DispositionEvidence {
    /// Stable caller identity for an idempotent save.
    pub id: WorkbenchId,
    pub locator: SourceLocator,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum DispositionAction {
    Save {
        disposition: Disposition,
        author: String,
        text: String,
        evidence: Vec<DispositionEvidence>,
    },
    /// Existence and citation availability. Does not disclose any saved text.
    Reopen,
    /// Explicit detail for this one note, or for one of its admitted citations.
    ReadDetail { record_id: WorkbenchId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectDispositionRequest {
    pub selection: WindowScopeSelection,
    pub index_id: IndexId,
    pub id: WorkbenchId,
    pub request: DispositionAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectDispositionOutcome {
    Saved {
        id: WorkbenchId,
        saved_at_ms: u64,
        retention: Retention,
        capture: Option<Capture>,
        evidence: Vec<RecordReference>,
        evidence_omitted: bool,
    },
    RecordingOff,
    Missing,
    Expired,
    Found {
        id: WorkbenchId,
        author: String,
        disposition: Disposition,
        saved_at_ms: u64,
        retention: Retention,
        citations: Vec<DispositionCitation>,
    },
    NoteDetail {
        id: WorkbenchId,
        text: String,
    },
    EvidenceDetail {
        id: WorkbenchId,
        locator: SourceLocator,
        excerpt_state: ExcerptState,
        excerpt: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum DispositionCitation {
    Available {
        id: WorkbenchId,
        locator: SourceLocator,
    },
    Unavailable {
        id: WorkbenchId,
        reason: CitationRefusal,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CitationRefusal {
    OutOfScope,
    PublicationUnavailable,
    StalePublication,
    Missing,
    Expired,
}

impl CitationRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::OutOfScope => "workbench_disposition_out_of_scope",
            Self::PublicationUnavailable => "workbench_disposition_publication_unavailable",
            Self::StalePublication => "workbench_disposition_stale_publication",
            Self::Missing => "workbench_disposition_citation_missing",
            Self::Expired => "workbench_disposition_citation_expired",
        }
    }
}
impl std::fmt::Display for CitationRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for CitationRefusal {}

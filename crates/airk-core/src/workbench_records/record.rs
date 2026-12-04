// SPDX-License-Identifier: Apache-2.0
//! Local record classes and conversation capture.

use super::*;
use sha2::{Digest, Sha256};

pub const RECORD_SCHEMA: &str = "airk.workbench.record/1";
pub const CONVERSATION_SCHEMA: &str = "airk.workbench.conversation/1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum RecordVersion {
    #[serde(rename = "airk.workbench.record/1")]
    V1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecordClass {
    Conversation,
    Brief,
    Decision,
    SelectedEvidence,
    ChangeReport,
    ReviewNote,
    Activity,
    SavedQuery,
    ReusableReadPlan,
}

impl RecordClass {
    pub const ALL: [Self; 9] = [
        Self::Conversation,
        Self::Brief,
        Self::Decision,
        Self::SelectedEvidence,
        Self::ChangeReport,
        Self::ReviewNote,
        Self::Activity,
        Self::SavedQuery,
        Self::ReusableReadPlan,
    ];

    pub const fn default_capture(self) -> Option<Capture> {
        match self {
            Self::Activity | Self::Conversation => Some(Capture::Outline),
            Self::SavedQuery | Self::ReusableReadPlan => Some(Capture::FullText),
            _ => None,
        }
    }

    pub const fn is_recipe(self) -> bool {
        matches!(self, Self::SavedQuery | Self::ReusableReadPlan)
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Brief => "brief",
            Self::Decision => "decision",
            Self::SelectedEvidence => "selected_evidence",
            Self::ChangeReport => "change_report",
            Self::ReviewNote => "review_note",
            Self::Activity => "activity",
            Self::SavedQuery => "saved_query",
            Self::ReusableReadPlan => "reusable_read_plan",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordReference {
    pub class: RecordClass,
    pub id: WorkbenchId,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SourceLocator>")]
    pub locator: Option<SourceLocator>,
}

impl RecordReference {
    fn validate(&self, index: IndexId) -> Checked<()> {
        if let Some(locator) = &self.locator {
            require(self.class == RecordClass::SelectedEvidence)?;
            locator.validate(index)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WitnessReference {
    pub event_id: WorkbenchId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Authority {
    Unverified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExcerptState {
    LocationOnly,
    SourceExcerpt,
    EditedExcerpt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StatementBasis {
    ObservedResult,
    StatedRationale,
    InferredRisk,
    OpenQuestion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportStatement {
    pub text: String,
    pub basis: StatementBasis,
    pub references: Vec<RecordReference>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    RequestOwnerApproval,
    OfferPatch,
    HoldSignOff,
    AcceptWording,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActivityState {
    Reviewed,
    Reverted,
    Observed,
    Passed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationState {
    Open,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentPacket {
    pub destination: String,
    #[serde(deserialize_with = "nullable")]
    pub attachment: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub attachment_sha256: Option<Sha256Digest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationTurn {
    pub turn_id: WorkbenchId,
    pub session_id: WorkbenchId,
    #[serde(deserialize_with = "nullable")]
    pub prompt: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub reply: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub sent_packet: Option<SentPacket>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conversation {
    schema: String,
    pub conversation_id: WorkbenchId,
    #[serde(deserialize_with = "nullable")]
    pub supersedes: Option<RecordReference>,
    pub title: String,
    pub state: ConversationState,
    capture: Capture,
    pub turns: Vec<ConversationTurn>,
}

impl Conversation {
    pub fn new(conversation_id: WorkbenchId, title: String, state: ConversationState) -> Self {
        Self {
            schema: CONVERSATION_SCHEMA.into(),
            conversation_id,
            supersedes: None,
            title,
            state,
            capture: Capture::Outline,
            turns: Vec::new(),
        }
    }

    pub fn capture(&self) -> Capture {
        self.capture
    }

    fn project(&mut self, capture: Capture) {
        self.capture = capture;
        if capture == Capture::Outline {
            for turn in &mut self.turns {
                turn.prompt = None;
                turn.reply = None;
                if let Some(packet) = &mut turn.sent_packet {
                    packet.attachment = None;
                    packet.attachment_sha256 = None;
                }
            }
        }
    }

    fn validate(&self) -> Checked<()> {
        if self.schema != CONVERSATION_SCHEMA {
            return Err(FormatRefusal::UnknownVersion);
        }
        if let Some(reference) = &self.supersedes {
            require(reference.class == RecordClass::Conversation && reference.locator.is_none())?;
        }
        let mut seen = std::collections::BTreeSet::new();
        for turn in &self.turns {
            require(seen.insert(turn.turn_id))?;
            let packet = turn.sent_packet.as_ref();
            if self.capture == Capture::Outline {
                if turn.prompt.is_some()
                    || turn.reply.is_some()
                    || packet
                        .is_some_and(|p| p.attachment.is_some() || p.attachment_sha256.is_some())
                {
                    return Err(FormatRefusal::OutlineContainsConversationText);
                }
            } else {
                require(turn.prompt.is_some())?;
                if let Some(packet) = packet {
                    let text = packet
                        .attachment
                        .as_deref()
                        .ok_or(FormatRefusal::InvalidPayload)?;
                    require(
                        packet.attachment_sha256
                            == Some(Sha256Digest::from_bytes(
                                Sha256::digest(text.as_bytes()).into(),
                            )),
                    )?;
                }
            }
        }
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> Checked<Self> {
        let row: Self = decode(bytes, CONVERSATION_SCHEMA, MAX_RECORD_BYTES)?;
        row.validate()?;
        Ok(row)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "class", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordBody {
    Conversation {
        conversation: Conversation,
    },
    Brief {
        version: u32,
        purpose: String,
        recipient: String,
        text: String,
        references: Vec<RecordReference>,
    },
    Decision {
        text: String,
        decided_by: String,
        authority: Authority,
        scope: String,
        #[serde(deserialize_with = "nullable")]
        corrects: Option<RecordReference>,
        references: Vec<RecordReference>,
    },
    SelectedEvidence {
        source: SourceLocator,
        #[serde(deserialize_with = "nullable")]
        excerpt: Option<String>,
        excerpt_state: ExcerptState,
        witnesses: Vec<WitnessReference>,
    },
    ChangeReport {
        requested: Vec<ReportStatement>,
        decided_by: Vec<ReportStatement>,
        rationale: Vec<ReportStatement>,
        changes: Vec<ReportStatement>,
        evidence: Vec<ReportStatement>,
        remaining: Vec<ReportStatement>,
    },
    ReviewNote {
        text: String,
        author: String,
        #[serde(deserialize_with = "nullable")]
        disposition: Option<Disposition>,
        references: Vec<RecordReference>,
    },
    Activity {
        session_id: WorkbenchId,
        through_sequence: u64,
        state: ActivityState,
        witnesses: Vec<WitnessReference>,
    },
    SavedQuery {
        recipe: SavedQuery,
    },
    ReusableReadPlan {
        recipe: ReusableReadPlan,
    },
}

impl RecordBody {
    pub fn report_questions(&self) -> Option<[&[ReportStatement]; 6]> {
        let Self::ChangeReport {
            requested,
            decided_by,
            rationale,
            changes,
            evidence,
            remaining,
        } = self
        else {
            return None;
        };
        Some([
            requested, decided_by, rationale, changes, evidence, remaining,
        ])
    }

    pub fn references(&self) -> Vec<&RecordReference> {
        match self {
            Self::Conversation { conversation } => conversation.supersedes.iter().collect(),
            Self::Decision {
                references,
                corrects,
                ..
            } => corrects.iter().chain(references).collect(),
            Self::Brief { references, .. } | Self::ReviewNote { references, .. } => {
                references.iter().collect()
            }
            Self::ChangeReport { .. } => self
                .report_questions()
                .into_iter()
                .flatten()
                .flatten()
                .flat_map(|statement| &statement.references)
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn witnesses(&self) -> &[WitnessReference] {
        match self {
            Self::Activity { witnesses, .. } | Self::SelectedEvidence { witnesses, .. } => {
                witnesses
            }
            _ => &[],
        }
    }

    pub const fn class(&self) -> RecordClass {
        match self {
            Self::Conversation { .. } => RecordClass::Conversation,
            Self::Brief { .. } => RecordClass::Brief,
            Self::Decision { .. } => RecordClass::Decision,
            Self::SelectedEvidence { .. } => RecordClass::SelectedEvidence,
            Self::ChangeReport { .. } => RecordClass::ChangeReport,
            Self::ReviewNote { .. } => RecordClass::ReviewNote,
            Self::Activity { .. } => RecordClass::Activity,
            Self::SavedQuery { .. } => RecordClass::SavedQuery,
            Self::ReusableReadPlan { .. } => RecordClass::ReusableReadPlan,
        }
    }

    pub fn capture(&self) -> Option<Capture> {
        match self {
            Self::Conversation { conversation } => Some(conversation.capture()),
            Self::SavedQuery { recipe } => Some(recipe.capture),
            Self::ReusableReadPlan { recipe } => Some(recipe.capture),
            _ => None,
        }
    }

    fn project(&mut self, capture: Capture) -> Checked<()> {
        match self {
            Self::Conversation { conversation } => conversation.project(capture),
            Self::SavedQuery { recipe } => recipe.project(capture),
            Self::ReusableReadPlan { recipe } => recipe.project(capture),
            _ => return Err(FormatRefusal::InvalidPayload),
        }
        Ok(())
    }

    fn validate(&self, index: IndexId) -> Checked<()> {
        let validate_refs =
            |references: &[RecordReference]| references.iter().try_for_each(|r| r.validate(index));
        match self {
            Self::Conversation { conversation } => conversation.validate(),
            Self::Brief {
                version,
                references,
                ..
            } => {
                require(*version > 0)?;
                validate_refs(references)
            }
            Self::Decision {
                corrects,
                references,
                ..
            } => {
                if let Some(reference) = corrects {
                    require(reference.class == RecordClass::Decision)?;
                    reference.validate(index)?;
                }
                validate_refs(references)
            }
            Self::SelectedEvidence {
                source,
                excerpt,
                excerpt_state,
                ..
            } => {
                source.validate(index)?;
                require(match excerpt_state {
                    ExcerptState::LocationOnly => excerpt.is_none(),
                    ExcerptState::SourceExcerpt => {
                        excerpt.is_some()
                            && source.content_sha256.is_some()
                            && source.lines.is_some()
                    }
                    ExcerptState::EditedExcerpt => excerpt.is_some(),
                })
            }
            Self::ChangeReport {
                requested,
                decided_by,
                rationale,
                changes,
                evidence,
                remaining,
            } => {
                for statement in [
                    requested, decided_by, rationale, changes, evidence, remaining,
                ]
                .into_iter()
                .flatten()
                {
                    require(
                        statement.basis != StatementBasis::ObservedResult
                            || !statement.references.is_empty(),
                    )?;
                    validate_refs(&statement.references)?;
                }
                Ok(())
            }
            Self::ReviewNote { references, .. } => validate_refs(references),
            Self::SavedQuery { recipe } => recipe.validate(),
            Self::ReusableReadPlan { recipe } => recipe.validate(),
            Self::Activity {
                through_sequence, ..
            } => require((1..=MAX_JSON_INTEGER).contains(through_sequence)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordDraft {
    pub id: WorkbenchId,
    pub index_id: IndexId,
    pub body: RecordBody,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkRecord {
    schema: RecordVersion,
    pub id: WorkbenchId,
    pub index_id: IndexId,
    pub saved_at_ms: u64,
    pub retention: Retention,
    pub body: RecordBody,
}

impl WorkRecord {
    pub fn stamp(
        mut input: RecordDraft,
        now_ms: u64,
        retention: RetentionMode,
        capture: Option<Capture>,
    ) -> Checked<Self> {
        require(input.body.capture().is_some() == capture.is_some())?;
        if let Some(capture) = capture {
            if input.body.class().is_recipe() {
                input.body.validate(input.index_id)?;
            }
            input.body.project(capture)?;
        }
        input.body.validate(input.index_id)?;
        Ok(Self {
            schema: RecordVersion::V1,
            id: input.id,
            index_id: input.index_id,
            saved_at_ms: now_ms,
            retention: retention.stamp(now_ms)?,
            body: input.body,
        })
    }

    /// Only the project disposition repository may use this constructor. Every
    /// evidence row retains its own index, root and publication.
    pub fn stamp_project_disposition(
        input: RecordDraft,
        now_ms: u64,
        retention: RetentionMode,
    ) -> Checked<Self> {
        Self::validate_project_disposition(&input.body)?;
        Ok(Self {
            schema: RecordVersion::V1,
            id: input.id,
            index_id: input.index_id,
            saved_at_ms: now_ms,
            retention: retention.stamp(now_ms)?,
            body: input.body,
        })
    }

    fn validate_project_disposition(body: &RecordBody) -> Checked<()> {
        let RecordBody::ReviewNote {
            disposition: Some(_),
            references,
            ..
        } = body
        else {
            return Err(FormatRefusal::InvalidPayload);
        };
        for reference in references {
            let locator = reference
                .locator
                .as_ref()
                .ok_or(FormatRefusal::InvalidPayload)?;
            require(reference.class == RecordClass::SelectedEvidence)?;
            reference.validate(locator.index_id)?;
        }
        Ok(())
    }

    pub fn is_multi_index_disposition(&self) -> bool {
        matches!(&self.body, RecordBody::ReviewNote { disposition: Some(_), references, .. }
            if references.iter().filter_map(|r|r.locator.as_ref()).any(|source|source.index_id != self.index_id))
    }

    /// Decode the owning note before checking each reference against the live
    /// project. This only validates its stored structure and retention.
    pub fn decode_project_disposition(bytes: &[u8]) -> Checked<Self> {
        let row: Self = decode(bytes, RECORD_SCHEMA, MAX_RECORD_BYTES)?;
        row.retention.validate(row.saved_at_ms)?;
        Self::validate_project_disposition(&row.body)?;
        Ok(row)
    }

    pub fn decode(bytes: &[u8]) -> Checked<Self> {
        let row: Self = decode(bytes, RECORD_SCHEMA, MAX_RECORD_BYTES)?;
        row.validate()?;
        Ok(row)
    }

    pub(super) fn validate(&self) -> Checked<()> {
        self.retention.validate(self.saved_at_ms)?;
        self.body.validate(self.index_id)
    }

    pub fn matches_retry(&self, mut input: RecordDraft, admitted: Option<Capture>) -> bool {
        if self.id != input.id || self.index_id != input.index_id {
            return false;
        }
        let mut retained = self.body.clone();
        if input.body.class() != retained.class() {
            return false;
        }
        if let (Some(original), Some(admitted)) = (retained.capture(), admitted) {
            let compare_at = original.narrower(admitted);
            if input.body.project(compare_at).is_err() || retained.project(compare_at).is_err() {
                return false;
            }
        }
        retained == input.body
    }
}

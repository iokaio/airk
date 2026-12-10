// SPDX-License-Identifier: Apache-2.0
//! Pure preparation of an immutable, owner-bound Workbench turn.

mod prepare;
mod secrets;
pub(crate) use secrets::decision_text_has_local_path;
pub use secrets::{detect_secret_source, detect_secret_text, redact_agent_diagnostic};

pub use prepare::{freeze_turn, validate_evidence_draft};

use crate::{
    combined_reads::QualifiedOrigin,
    identity::{Incarnation, Sha256Digest},
    index_catalog::encoded_size,
};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_ATTACHMENT_BYTES: u32 = 4_096;
pub const MAX_ATTACHMENT_BYTES: u32 = 32_768;
pub const MAX_TURN_REQUEST_JSON_BYTES: usize = 131_072;
const MAX_ENTRIES: usize = 128;
const MAX_ITEM_TEXT_BYTES: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum RequestSchema {
    #[serde(rename = "airk.workbench.turn-request/1")]
    V1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum ResultSchema {
    #[serde(rename = "airk.workbench.turn-result/1")]
    V1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum AttachmentSchema {
    #[serde(rename = "airk.workbench.attachment/1")]
    V1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRole {
    User,
    Assistant,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryEntry {
    pub role: HistoryRole,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HistoryChoice {
    Keep,
    Exclude,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryDraft {
    pub entry: HistoryEntry,
    pub choice: HistoryChoice,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleSkill {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcerptLines {
    pub first: u32,
    pub last: u32,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum EvidenceEdit {
    Original,
    Trim { start: usize, end: usize },
    Replace(String),
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum EvidenceOrigin {
    Source(QualifiedOrigin),
    Screen(ScreenEvidenceOrigin),
}

impl From<QualifiedOrigin> for EvidenceOrigin {
    fn from(origin: QualifiedOrigin) -> Self {
        Self::Source(origin)
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScreenEvidenceOrigin {
    pub screen_context: ScreenContextOrigin,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScreenContextOrigin {
    pub operation: ScreenOperation,
    pub read_scope_id: Sha256Digest,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScreenOperation {
    ReviewChanges,
    CoveringTests,
    RelatedCode,
    SessionMap,
}

impl ScreenOperation {
    pub const fn tool(self) -> &'static str {
        match self {
            Self::ReviewChanges => crate::changes::review::OPERATION,
            Self::CoveringTests => "covering_tests",
            Self::RelatedCode => "related_code",
            Self::SessionMap => "session_map",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceDraft {
    pub id: Incarnation,
    pub origin: EvidenceOrigin,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<ExcerptLines>")]
    pub lines: Option<ExcerptLines>,
    pub original_text: String,
    pub edit: EvidenceEdit,
    pub removed: bool,
    pub pinned: bool,
}

impl EvidenceDraft {
    pub fn screen(
        id: Incarnation,
        operation: ScreenOperation,
        read_scope_id: Sha256Digest,
        original_text: String,
    ) -> Result<Self> {
        let item = Self {
            id,
            origin: EvidenceOrigin::Screen(ScreenEvidenceOrigin {
                screen_context: ScreenContextOrigin {
                    operation,
                    read_scope_id,
                },
            }),
            lines: None,
            original_text,
            edit: EvidenceEdit::Original,
            removed: false,
            pinned: false,
        };
        validate_evidence_draft(&item)?;
        Ok(item)
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnDraft {
    pub revision: Incarnation,
    pub read_scope_id: Sha256Digest,
    pub destination: String,
    pub prompt: String,
    pub history: Vec<HistoryDraft>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<VisibleSkill>")]
    pub skill: Option<VisibleSkill>,
    pub context_enabled: bool,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<u32>")]
    pub attachment_budget_bytes: Option<u32>,
    pub evidence: Vec<EvidenceDraft>,
}

/// This exact value is supplied to the private host. The digest is over the
/// attachment bytes only. Click reconciliation compares the entire request.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnRequest {
    schema: RequestSchema,
    packet_id: Incarnation,
    read_scope_id: Sha256Digest,
    destination: String,
    prompt: String,
    history: Vec<HistoryEntry>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<VisibleSkill>")]
    skill: Option<VisibleSkill>,
    context_enabled: bool,
    attachment_budget_bytes: u32,
    attachment_utf8: String,
    packet_sha256: Sha256Digest,
}

impl TurnRequest {
    pub fn packet_id(&self) -> Incarnation {
        self.packet_id
    }
    pub fn packet_sha256(&self) -> Sha256Digest {
        self.packet_sha256
    }
    pub fn read_scope_id(&self) -> Sha256Digest {
        self.read_scope_id
    }
    pub fn destination(&self) -> &str {
        &self.destination
    }
    pub fn prompt(&self) -> &str {
        &self.prompt
    }
    pub fn history(&self) -> &[HistoryEntry] {
        &self.history
    }
    pub fn skill(&self) -> Option<&VisibleSkill> {
        self.skill.as_ref()
    }

    pub fn context_enabled(&self) -> bool {
        self.context_enabled
    }

    /// Extract the exact UTF-8 attachment from a frozen packet for display.
    pub fn into_attachment_text(self) -> String {
        self.attachment_utf8
    }

    pub fn attachment_bytes(&self) -> &[u8] {
        self.attachment_utf8.as_bytes()
    }

    /// Validate the wire request by comparing its attachment to canonical bytes.
    /// The host separately verifies the live click, route and scope binding.
    pub fn validate(&self) -> Result<()> {
        self.validate_with_origins(|_| true)
    }

    /// Validate the 1B bytes and check each included origin against the native
    /// read evidence the caller retained with the 1A selection.
    pub fn validate_with_origins(
        &self,
        mut admitted: impl FnMut(&QualifiedOrigin) -> bool,
    ) -> Result<()> {
        self.validate_sections()?;
        ensure!(
            self.attachment_bytes().len() <= self.attachment_budget_bytes as usize
                && (self.context_enabled || self.attachment_utf8.is_empty())
                && digest(self.attachment_bytes()) == self.packet_sha256,
            "invalid Workbench attachment length, capture or hash"
        );
        if !self.attachment_utf8.is_empty() {
            let parsed: Attachment<AttachmentItem> = serde_json::from_str(&self.attachment_utf8)?;
            ensure!(
                (1..=MAX_ENTRIES).contains(&parsed.items.len()),
                "invalid Workbench attachment item count"
            );
            for item in &parsed.items {
                validate_origin(&item.origin, item.lines, Some(self.read_scope_id))?;
                ensure!(
                    match &item.origin {
                        EvidenceOrigin::Source(origin) => admitted(origin),
                        EvidenceOrigin::Screen(_) => true,
                    } && item.text.len() <= MAX_ITEM_TEXT_BYTES
                        && secrets::detect(&item.origin, &item.text).is_none(),
                    "invalid Workbench attachment evidence"
                );
            }
            ensure!(
                parsed.compact()? == self.attachment_utf8,
                "Workbench attachment is not canonical compact JSON"
            );
        }
        ensure!(
            encoded_size(self, MAX_TURN_REQUEST_JSON_BYTES).is_ok(),
            "Workbench request exceeds private frame budget"
        );
        Ok(())
    }

    fn validate_sections(&self) -> Result<()> {
        ensure!(
            nonzero(self.packet_id)
                && valid_budget(self.attachment_budget_bytes)
                && !self.destination.trim().is_empty()
                && self.destination.len() <= 256
                && !self.destination.chars().any(char::is_control)
                && self.prompt.len() <= 8_192
                && self.history.len() <= MAX_ENTRIES
                && self
                    .history
                    .iter()
                    .map(|entry| entry.text.len())
                    .sum::<usize>()
                    <= 16_384
                && self
                    .skill
                    .as_ref()
                    .is_none_or(|skill| !skill.name.trim().is_empty()
                        && skill.name.len() <= 128
                        && skill.text.len() <= 4_096),
            "invalid Workbench turn sections"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OmissionReason {
    UserRemoved,
    SecretRedaction,
    Budget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SecretRule {
    SensitivePath,
    PrivateKeyMarker,
    CredentialKey,
    CredentialPrefix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Omission {
    pub item_id: Incarnation,
    pub reason: OmissionReason,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SecretRule>")]
    pub secret_rule: Option<SecretRule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PacketReceipt {
    pub packet_id: Incarnation,
    pub draft_revision: Incarnation,
    pub destination: String,
    pub packet_sha256: Sha256Digest,
    pub attachment_bytes: u32,
    pub attachment_budget_bytes: u32,
    pub context_enabled: bool,
    pub included_item_ids: Vec<Incarnation>,
    pub omissions: Vec<Omission>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlockReason {
    StalePreview,
    InvalidDraft,
    OversizedPins,
    RequestTooLarge,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum TurnOutcome {
    Ready {
        request: Box<TurnRequest>,
        receipt: PacketReceipt,
    },
    Blocked {
        reason: BlockReason,
        pin_ids: Vec<Incarnation>,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<u32>")]
        required_bytes: Option<u32>,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<u32>")]
        attachment_budget_bytes: Option<u32>,
        omissions: Vec<Omission>,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnResult {
    schema: ResultSchema,
    pub outcome: TurnOutcome,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ExcerptState {
    Original,
    Trimmed,
    Edited,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attachment<T> {
    schema: AttachmentSchema,
    items: Vec<T>,
}

impl<T: Serialize> Attachment<T> {
    fn compact(&self) -> serde_json::Result<String> {
        if self.items.is_empty() {
            Ok(String::new())
        } else {
            serde_json::to_string(self)
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachmentItem<O = EvidenceOrigin, T = String> {
    origin: O,
    #[serde(deserialize_with = "nullable")]
    lines: Option<ExcerptLines>,
    state: ExcerptState,
    text: T,
}

fn nullable_schema<T: JsonSchema>(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    generator.subschema_for::<Option<T>>()
}

fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

fn validate_origin(
    origin: &EvidenceOrigin,
    lines: Option<ExcerptLines>,
    scope: Option<Sha256Digest>,
) -> Result<()> {
    let origin = match origin {
        EvidenceOrigin::Source(origin) => origin,
        EvidenceOrigin::Screen(origin) => {
            let captured = origin.screen_context.read_scope_id;
            ensure!(
                lines.is_none()
                    && captured.as_bytes() != &[0; 32]
                    && scope.is_none_or(|scope| scope == captured),
                "invalid Workbench screen-context scope or locator"
            );
            return Ok(());
        }
    };
    origin.validate_for(origin.project_ids.is_empty())?;
    ensure!(
        !origin.source_relative_path.chars().any(char::is_control)
            && !origin.publication.collection.chars().any(char::is_control)
            && lines.is_none_or(|range| range.first != 0 && range.last >= range.first),
        "invalid Workbench source locator"
    );
    Ok(())
}

fn valid_budget(cap: u32) -> bool {
    (DEFAULT_ATTACHMENT_BYTES..=MAX_ATTACHMENT_BYTES).contains(&cap)
}

fn nonzero(id: Incarnation) -> bool {
    id.as_bytes() != &[0; 16]
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

/// Schema roots for the existing Rust to TypeScript renderer.
pub fn schema_document() -> serde_json::Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    generator.subschema_for::<TurnRequest>();
    generator.subschema_for::<TurnResult>();
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "AIRK Workbench turn packet",
        "workbench_packet_contract": 1,
        "roots": ["TurnRequest", "TurnResult"],
        "$defs": generator.definitions(),
    })
}

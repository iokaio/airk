// SPDX-License-Identifier: Apache-2.0
//! Native types for local Workbench payloads. The service admits callers and Store owns disk I/O.

mod case;
mod disposition;
pub mod reads;
mod recipe;
mod record;
mod strict_json;
mod trail;
pub mod trail_management;
pub mod transfer;
mod workspace_change;

pub use case::*;
pub use disposition::*;
pub use recipe::*;
pub use record::*;
pub use trail::*;
pub use workspace_change::*;

use crate::{
    identity::{Incarnation, RevisionToken, Sha256Digest, framed_digest},
    index_catalog::{IndexId, SourceRootId, relative_path},
};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

/// Check that a UTF-8 payload has unique object keys before typed parsing.
pub fn require_unique_json_keys(bytes: &[u8]) -> Result<(), FormatRefusal> {
    strict_json::require_unique_keys(bytes)
}

pub const MAX_EVENT_BYTES: usize = 65_536;
pub const MAX_RECORD_BYTES: usize = 1_048_576;
pub const MAX_JSON_INTEGER: u64 = 9_007_199_254_740_991;
const NINETY_DAYS_MS: u64 = 7_776_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatRefusal {
    UnknownVersion,
    DuplicateKey,
    InvalidPayload,
    WitnessStatusMismatch,
    MissingOutputHash,
    OutlineContainsTrailText,
    OutlineContainsConversationText,
}

impl FormatRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnknownVersion => "unknown_version",
            Self::DuplicateKey => "duplicate_key",
            Self::InvalidPayload => "invalid_payload",
            Self::WitnessStatusMismatch => "witness_status_mismatch",
            Self::MissingOutputHash => "missing_output_hash",
            Self::OutlineContainsTrailText => "outline_contains_trail_text",
            Self::OutlineContainsConversationText => "outline_contains_conversation_text",
        }
    }
}

impl std::fmt::Display for FormatRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for FormatRefusal {}

type Checked<T> = Result<T, FormatRefusal>;

fn require(value: bool) -> Checked<()> {
    value.then_some(()).ok_or(FormatRefusal::InvalidPayload)
}

fn nullable_schema<T: JsonSchema>(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<Option<T>>()
}

fn nullable<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d)
}

fn encoded_schema(bytes: &[u8], limit: usize) -> Checked<String> {
    #[derive(Deserialize)]
    struct Header {
        schema: String,
    }

    require(bytes.len() <= limit)?;
    strict_json::require_unique_keys(bytes)?;
    let header: Header =
        serde_json::from_slice(bytes).map_err(|_| FormatRefusal::InvalidPayload)?;
    Ok(header.schema)
}

fn decode<T: DeserializeOwned>(bytes: &[u8], schema: &str, limit: usize) -> Checked<T> {
    if encoded_schema(bytes, limit)? != schema {
        return Err(FormatRefusal::UnknownVersion);
    }
    serde_json::from_slice(bytes).map_err(|_| FormatRefusal::InvalidPayload)
}

pub fn payload_digest(schema: &str, bytes: &[u8]) -> Sha256Digest {
    framed_digest(schema.as_bytes(), &[bytes])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "Incarnation", into = "Incarnation")]
pub struct WorkbenchId(Incarnation);

impl JsonSchema for WorkbenchId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "WorkbenchId".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        // Anchor the possible positions of the first nonzero nibble.
        let alternatives = (0..32)
            .map(|zeros| format!("0{{{zeros}}}[1-9a-f][0-9a-f]{{{}}}", 31 - zeros))
            .collect::<Vec<_>>()
            .join("|");
        json_schema!({"type": "string", "pattern": format!("^({alternatives})$")})
    }
}

impl TryFrom<Incarnation> for WorkbenchId {
    type Error = FormatRefusal;

    fn try_from(id: Incarnation) -> Checked<Self> {
        require(id.as_bytes() != &[0; 16])?;
        Ok(Self(id))
    }
}

impl From<WorkbenchId> for Incarnation {
    fn from(id: WorkbenchId) -> Self {
        id.0
    }
}

impl std::str::FromStr for WorkbenchId {
    type Err = FormatRefusal;

    fn from_str(value: &str) -> Checked<Self> {
        Incarnation::from_str(value)
            .map_err(|_| FormatRefusal::InvalidPayload)?
            .try_into()
    }
}

impl std::fmt::Display for WorkbenchId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Capture {
    Outline,
    FullText,
}

impl Capture {
    pub fn narrower(self, other: Self) -> Self {
        if self == Self::Outline || other == Self::Outline {
            Self::Outline
        } else {
            Self::FullText
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::FullText => "full_text",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetentionMode {
    #[serde(rename = "days_90")]
    Days90,
    UntilRemoved,
}

impl RetentionMode {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Days90 => "days_90",
            Self::UntilRemoved => "until_removed",
        }
    }

    pub fn stamp(self, saved_at_ms: u64) -> Checked<Retention> {
        require(saved_at_ms <= MAX_JSON_INTEGER)?;
        let expires_at_ms = match self {
            Self::Days90 => {
                let expiry = saved_at_ms + NINETY_DAYS_MS;
                require(expiry <= MAX_JSON_INTEGER)?;
                Some(expiry)
            }
            Self::UntilRemoved => None,
        };
        Ok(Retention {
            mode: self,
            expires_at_ms,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Retention {
    pub mode: RetentionMode,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<u64>")]
    pub expires_at_ms: Option<u64>,
}

impl Retention {
    fn validate(self, saved_at_ms: u64) -> Checked<()> {
        require(self == self.mode.stamp(saved_at_ms)?)
    }

    pub fn expired_at(self, now_ms: u64) -> bool {
        self.expires_at_ms.is_some_and(|expiry| now_ms >= expiry)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RecordLineRange")]
pub struct LineRange {
    pub first: u32,
    pub last: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceLocator {
    pub index_id: IndexId,
    pub source_root_id: SourceRootId,
    pub publication: RevisionToken,
    pub source_relative_path: String,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<Sha256Digest>")]
    pub content_sha256: Option<Sha256Digest>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<LineRange>")]
    pub lines: Option<LineRange>,
}

impl SourceLocator {
    fn validate(&self, index: IndexId) -> Checked<()> {
        require(
            self.index_id == index
                && relative_path(&self.source_relative_path, false).is_ok()
                && !self.source_relative_path.chars().any(char::is_control)
                && self.lines.is_none_or(|r| r.first > 0 && r.last >= r.first),
        )
    }
}

impl JsonSchema for SourceRootId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SourceRootId".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": "^src_[0-9a-f]{32}$"})
    }
}

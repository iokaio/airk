// SPDX-License-Identifier: Apache-2.0
//! Argument shapes and pure read decisions for an already admitted snapshot.

mod cursor;
mod list;
mod projection;

pub use cursor::*;
pub use list::*;
pub use projection::*;

use super::{
    ActivityState, Authority, Capture, Disposition, ExcerptState, GapKind, MAX_JSON_INTEGER,
    Observation, RecordClass, RecordReference, ReportStatement, Retention, SourceLocator,
    TrailEvent, WitnessReference, WorkbenchId, nullable, nullable_schema,
};
use crate::{
    agent_assist::receipt::Termination,
    identity::{Sha256Digest, framed_digest},
    index_catalog::{IndexId, SourceRootId, encoded_size, relative_path},
};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const TRAIL_QUERY_TOOL: &str = "trail_query";
pub const READ_WORK_TOOL: &str = "read_work";
pub const TRAIL_QUERY_SCHEMA: &str = "airk.workbench.trail-query/1";
pub const READ_WORK_SCHEMA: &str = "airk.workbench.read-work/1";

const DEFAULT_LIMIT: u16 = 50;
const MAX_LIMIT: u16 = 100;
const DEFAULT_BYTES: u32 = 32_768;
const MIN_BYTES: u32 = 4_096;
const MAX_BYTES: u32 = 65_536;
const MAX_CURSOR_BYTES: usize = 4_096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CurrentSession {
    #[default]
    Current,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SessionSelector {
    Current(CurrentSession),
    Exact(WorkbenchId),
}

impl Default for SessionSelector {
    fn default() -> Self {
        Self::Current(CurrentSession::Current)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    CommandLaunch,
    CommandExit,
    AgentStatement,
    OutputAssertion,
    FileAction,
    TestReceipt,
    CaseWitness,
    McpRead,
    AgentDecision,
    Gap,
    WorkspaceChange,
    #[serde(rename = "workspace_change_coverage")]
    WorkspaceCoverage,
}

impl From<&Observation> for EventKind {
    fn from(observation: &Observation) -> Self {
        match observation {
            Observation::CommandLaunch { .. } => Self::CommandLaunch,
            Observation::CommandExit { .. } => Self::CommandExit,
            Observation::AgentStatement { .. } => Self::AgentStatement,
            Observation::OutputAssertion { .. } => Self::OutputAssertion,
            Observation::FileAction { .. } => Self::FileAction,
            Observation::TestReceipt { .. } => Self::TestReceipt,
            Observation::CaseWitness(_) => Self::CaseWitness,
            Observation::McpRead(_) => Self::McpRead,
            Observation::AgentDecision(_) => Self::AgentDecision,
            Observation::Gap => Self::Gap,
            Observation::WorkspaceChange(_) => Self::WorkspaceChange,
            Observation::WorkspaceCoverage(_) => Self::WorkspaceCoverage,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadPath {
    pub source_root_id: SourceRootId,
    pub source_relative_path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrailQuery {
    /// An owning index selects storage only; the current grant admits all evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording_index: Option<IndexId>,
    pub session: Option<SessionSelector>,
    pub since: Option<u64>,
    pub until: Option<u64>,
    pub since_seq: Option<u64>,
    pub kinds: Option<Vec<EventKind>>,
    pub path: Option<ReadPath>,
    pub capture: Option<Capture>,
    pub limit: Option<u16>,
    pub max_bytes: Option<u32>,
    pub cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadBounds {
    pub limit: u16,
    pub max_bytes: u32,
}

impl ReadBounds {
    fn resolve(limit: Option<u16>, max_bytes: Option<u32>, cursor: Option<&str>) -> Result<Self> {
        let limit = limit.unwrap_or(DEFAULT_LIMIT);
        let max_bytes = max_bytes.unwrap_or(DEFAULT_BYTES);
        ensure!(
            (1..=MAX_LIMIT).contains(&limit) && (MIN_BYTES..=MAX_BYTES).contains(&max_bytes),
            "invalid Workbench read budget"
        );
        ensure!(
            cursor.is_none_or(|c| !c.is_empty()
                && c.len() <= MAX_CURSOR_BYTES
                && !c.chars().any(char::is_control)),
            "invalid Workbench continuation"
        );
        Ok(Self { limit, max_bytes })
    }

    pub fn fits(self, payload: &impl Serialize) -> bool {
        encoded_size(payload, self.max_bytes as usize).is_ok()
    }
}

impl TrailQuery {
    pub fn validate(&self) -> Result<ReadBounds> {
        ensure!(
            [self.since, self.until, self.since_seq]
                .into_iter()
                .flatten()
                .all(|value| value <= MAX_JSON_INTEGER)
                && (self.since_seq.is_none() || (self.since.is_none() && self.until.is_none()))
                && self
                    .since
                    .zip(self.until)
                    .is_none_or(|(since, until)| since < until),
            "invalid Workbench trail window"
        );
        if let Some(kinds) = &self.kinds {
            ensure!(
                (1..=7).contains(&kinds.len())
                    && kinds
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        == kinds.len(),
                "invalid Workbench trail kinds"
            );
        }
        if let Some(path) = &self.path {
            relative_path(&path.source_relative_path, false)?;
            ensure!(
                !path.source_relative_path.chars().any(char::is_control),
                "invalid Workbench trail path"
            );
        }
        ReadBounds::resolve(self.limit, self.max_bytes, self.cursor.as_deref())
    }

    /// The caller already admitted the index/session and validated the selectors.
    pub fn matches(&self, event: &TrailEvent) -> bool {
        self.since.is_none_or(|since| event.observed_at_ms >= since)
            && self.until.is_none_or(|until| event.observed_at_ms < until)
            && self.since_seq.is_none_or(|after| event.sequence > after)
            && self
                .kinds
                .as_ref()
                .is_none_or(|kinds| kinds.contains(&EventKind::from(&event.event)))
            && self.path.as_ref().is_none_or(|path| {
                event.event.locators().iter().any(|locator| {
                    locator.source_root_id == path.source_root_id
                        && locator.source_relative_path == path.source_relative_path
                }) || event
                    .event
                    .workspace_path()
                    .is_some_and(|(root, relative)| {
                        root == path.source_root_id && relative == path.source_relative_path
                    })
            })
    }

    /// Only request selectors. A native cursor additionally authenticates
    /// the service instance, admitted scope, resolved session and page fence.
    pub fn selector_fingerprint(&self) -> Result<Sha256Digest> {
        let bounds = self.validate()?;
        let mut args = self.clone();
        args.cursor = None;
        args.session = Some(args.session.unwrap_or_default());
        args.capture = Some(args.capture.unwrap_or(Capture::Outline));
        args.limit = Some(bounds.limit);
        args.max_bytes = Some(bounds.max_bytes);
        if let Some(kinds) = args.kinds.as_mut() {
            kinds.sort_unstable();
        }
        fingerprint(b"airk.workbench.trail-query-selector/1", &args)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkReadClass {
    Decision,
    Brief,
    ReviewNote,
    SelectedEvidence,
    ChangeReport,
    Activity,
    SavedQuery,
    ReusableReadPlan,
}

impl WorkReadClass {
    pub const ALL: [Self; 8] = [
        Self::Decision,
        Self::Brief,
        Self::ReviewNote,
        Self::SelectedEvidence,
        Self::ChangeReport,
        Self::Activity,
        Self::SavedQuery,
        Self::ReusableReadPlan,
    ];

    pub fn of(class: RecordClass) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| RecordClass::from(*candidate) == class)
    }
}

impl From<WorkReadClass> for RecordClass {
    fn from(class: WorkReadClass) -> Self {
        match class {
            WorkReadClass::Decision => Self::Decision,
            WorkReadClass::Brief => Self::Brief,
            WorkReadClass::ReviewNote => Self::ReviewNote,
            WorkReadClass::SelectedEvidence => Self::SelectedEvidence,
            WorkReadClass::ChangeReport => Self::ChangeReport,
            WorkReadClass::Activity => Self::Activity,
            WorkReadClass::SavedQuery => Self::SavedQuery,
            WorkReadClass::ReusableReadPlan => Self::ReusableReadPlan,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkReadRef {
    pub class: WorkReadClass,
    pub id: WorkbenchId,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkView {
    #[default]
    Detail,
    Trace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadWork {
    #[serde(rename = "ref")]
    pub reference: WorkReadRef,
    pub view: Option<WorkView>,
    pub limit: Option<u16>,
    pub max_bytes: Option<u32>,
    pub cursor: Option<String>,
}

impl ReadWork {
    pub fn validate(&self) -> Result<ReadBounds> {
        ensure!(
            self.cursor.is_none() || self.view == Some(WorkView::Trace),
            "Workbench detail has no continuation"
        );
        ReadBounds::resolve(self.limit, self.max_bytes, self.cursor.as_deref())
    }

    pub fn selector_fingerprint(&self) -> Result<Sha256Digest> {
        let bounds = self.validate()?;
        let mut args = self.clone();
        args.cursor = None;
        args.view = Some(args.view.unwrap_or_default());
        args.limit = Some(bounds.limit);
        args.max_bytes = Some(bounds.max_bytes);
        fingerprint(b"airk.workbench.read-work-selector/1", &args)
    }
}

fn fingerprint(domain: &[u8], value: &impl Serialize) -> Result<Sha256Digest> {
    Ok(framed_digest(domain, &[&serde_json::to_vec(value)?]))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReadRefusal {
    ByteLimit {
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<u32>")]
        required_bytes: Option<u32>,
    },
    CursorExpired,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TrailQueryOutcome {
    Page(Box<TrailPage>),
    Refused(ReadRefusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum TrailQueryVersion {
    #[serde(rename = "airk.workbench.trail-query/1")]
    V1,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrailQueryResult {
    schema: TrailQueryVersion,
    pub result: TrailQueryOutcome,
}

impl TrailQueryResult {
    pub fn from_page(page: TrailPage) -> Self {
        Self::new(TrailQueryOutcome::Page(Box::new(page)))
    }
    pub fn new(result: TrailQueryOutcome) -> Self {
        Self {
            schema: TrailQueryVersion::V1,
            result,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrailPage {
    pub status: TrailStatus,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<IndexId>")]
    pub index_id: Option<IndexId>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkbenchId>")]
    pub session_id: Option<WorkbenchId>,
    pub recording: Recording,
    pub client_coverage: ClientCoverage,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<Capture>")]
    pub supported_capture: Option<Capture>,
    pub disclosed_capture: Capture,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub write_folder_outside_project: bool,
    pub events: Vec<ProjectedEvent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable: Vec<UnavailableTrailRow>,
    pub gaps: Vec<TrailReadGap>,
    pub summary: TrailSummary,
    pub comparisons: Vec<TurnComparison>,
    pub related_leads: Vec<RelatedLead>,
    pub lead_coverage: LeadCoverage,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub next_cursor: Option<String>,
}

/// A withheld event identifies its position and turn in the admitted session and the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnavailableTrailRow {
    pub sequence: u64,
    pub turn_id: Option<WorkbenchId>,
    pub reason: super::CitationRefusal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadGapKind {
    UndisclosedText,
    SourceScopeOmitted,
    ScanLimited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TrailReadGapKind {
    Recorded(GapKind),
    Projected(ReadGapKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrailReadGap {
    pub kind: TrailReadGapKind,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<u32>")]
    pub count: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrailSummary {
    pub edited_locations: Vec<SourceLocator>,
    pub test_receipt_event_ids: Vec<WorkbenchId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnComparison {
    pub turn_id: WorkbenchId,
    pub asserted_event_ids: Vec<WorkbenchId>,
    pub observed_event_ids: Vec<WorkbenchId>,
    pub executions: Vec<ExecutionComparison>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExecutionComparison {
    pub execution_id: WorkbenchId,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<Termination>")]
    pub termination: Option<Termination>,
    pub output_check_event_ids: Vec<WorkbenchId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeadBasis {
    RelatedOpenNotWitnessed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelatedLead {
    pub locator: SourceLocator,
    pub basis: LeadBasis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeadCoverage {
    Complete,
    Partial,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ReadWorkOutcome {
    Page(Box<WorkPage>),
    Refused(ReadRefusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum ReadWorkVersion {
    #[serde(rename = "airk.workbench.read-work/1")]
    V1,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadWorkResult {
    schema: ReadWorkVersion,
    pub result: ReadWorkOutcome,
}

impl ReadWorkResult {
    pub fn from_page(page: WorkPage) -> Self {
        Self::new(ReadWorkOutcome::Page(Box::new(page)))
    }
    pub fn new(result: ReadWorkOutcome) -> Self {
        Self {
            schema: ReadWorkVersion::V1,
            result,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkDisclosureLevel {
    TitlesOnly,
    FullText,
}

impl WorkAccess {
    pub fn level(self) -> WorkDisclosureLevel {
        match self {
            Self::OwnerPrivate
            | Self::BrowserDetail { .. }
            | Self::Loopback {
                full_text: true, ..
            } => WorkDisclosureLevel::FullText,
            Self::BrowserTitles
            | Self::Loopback {
                full_text: false, ..
            } => WorkDisclosureLevel::TitlesOnly,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkPage {
    pub status: WorkStatus,
    pub view: WorkView,
    #[serde(rename = "ref")]
    pub reference: WorkReadRef,
    pub disclosure: WorkDisclosureLevel,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SavedWorkRecord>")]
    pub record: Option<SavedWorkRecord>,
    pub references: Vec<WorkTraceEntry>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkTraceStatus {
    Resolved,
    Expired,
    Missing,
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkTraceEntry {
    pub reference: RecordReference,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SourceLocator>")]
    pub retained_locator: Option<SourceLocator>,
    pub status: WorkTraceStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CitationRelation {
    Reference,
    Correction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkCitation {
    pub relation: CitationRelation,
    pub reference: RecordReference,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedWorkRecord {
    pub title: String,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub decision_owner: Option<String>,
    pub citations: Vec<WorkCitation>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SourceLocator>")]
    pub locator: Option<SourceLocator>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SavedWorkText>")]
    pub full_text: Option<SavedWorkText>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedWorkText {
    pub saved_at_ms: u64,
    pub retention: Retention,
    pub body: SavedWorkBody,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "class", rename_all = "snake_case", deny_unknown_fields)]
pub enum SavedWorkBody {
    Decision {
        text: String,
        authority: Authority,
        scope: String,
    },
    Brief {
        version: u32,
        purpose: String,
        recipient: String,
        text: String,
    },
    ReviewNote {
        text: String,
        author: String,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<Disposition>")]
        disposition: Option<Disposition>,
    },
    SelectedEvidence {
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<String>")]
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
    Activity {
        session_id: WorkbenchId,
        through_sequence: u64,
        state: ActivityState,
        witnesses: Vec<WitnessReference>,
    },
    SavedQuery {
        recipe: super::SavedQuery,
    },
    ReusableReadPlan {
        recipe: super::ReusableReadPlan,
    },
}

/// Adapts an already admitted native page to the Workbench I2 notice body.
/// The host owns W4 admission, cursor issuance and the final delivery check.
#[doc(hidden)]
pub fn project_i2_trail(
    page: &TrailPage,
    owner_id: crate::identity::Incarnation,
    scope_identity: Sha256Digest,
    range_verified: bool,
) -> serde_json::Value {
    use serde_json::json;

    let events: Vec<_> = page
        .events
        .iter()
        .take(32)
        .map(|projected| {
            let row = &projected.row;
            json!({
                "cursor": {
                    "owner_id": owner_id, "index_id": row.index_id, "session_id": row.session_id,
                    "scope_identity": scope_identity, "sequence": row.sequence,
                },
                "notice": {
                    "event_id": row.id, "index_id": row.index_id, "session_id": row.session_id,
                    "turn_id": row.turn_id, "sequence": row.sequence, "status": row.status,
                    "observation_kind": EventKind::from(&row.event),
                },
            })
        })
        .collect();
    let next_cursor = events.last().map(|event| &event["cursor"]);
    json!({
        "status": "trail_read",
        "events": events,
        "next_cursor": next_cursor,
        "gap": !range_verified,
    })
}

pub fn schema_document() -> serde_json::Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    generator.subschema_for::<TrailQuery>();
    generator.subschema_for::<ReadWork>();
    generator.subschema_for::<TrailQueryResult>();
    generator.subschema_for::<ReadWorkResult>();
    generator.subschema_for::<ReadWorkRequest>();
    generator.subschema_for::<ReadWorkResponse>();
    generator.subschema_for::<NativeReadWorkRequest>();
    generator.subschema_for::<NativeReadWorkResponse>();
    generator.subschema_for::<super::RecipeMutation>();
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "AIRK Workbench read contract draft",
        "workbench_reads_contract": 1,
        "roots": ["TrailQuery", "ReadWork", "TrailQueryResult", "ReadWorkResult", "ReadWorkRequest", "ReadWorkResponse", "WorkList", "WorkListResult", "ProjectWorkList", "ProjectWorkListResult", "NativeReadWorkRequest", "NativeReadWorkResponse", "RecipeMutation"],
        "$defs": generator.definitions(),
    })
}

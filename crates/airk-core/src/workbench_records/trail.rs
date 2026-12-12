// SPDX-License-Identifier: Apache-2.0
//! Trail observations and their observation boundary.

use super::*;
use crate::agent_assist::receipt::{CaptureState, Completion, Runner, Termination};

pub const TRAIL_SCHEMA: &str = "airk.workbench.trail-event/1";
pub const CASE_TRAIL_SCHEMA: &str = "airk.workbench.trail-event/2";
pub const MCP_TRAIL_SCHEMA: &str = "airk.workbench.trail-event/3";
pub const MCP_OUTCOME_TRAIL_SCHEMA: &str = "airk.workbench.trail-event/4";
pub const AGENT_DECISION_TRAIL_SCHEMA: &str = "airk.workbench.trail-event/5";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum TrailVersion {
    #[serde(rename = "airk.workbench.trail-event/1")]
    V1,
    #[serde(rename = "airk.workbench.trail-event/2")]
    V2,
    #[serde(rename = "airk.workbench.trail-event/3")]
    V3,
    #[serde(rename = "airk.workbench.trail-event/4")]
    V4,
    #[serde(rename = "airk.workbench.trail-event/5")]
    AgentDecision,
    #[serde(rename = "airk.workbench.trail-event/6")]
    Workspace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WitnessKind {
    WorkbenchHost,
    ClientHook,
    ClientStream,
    TypedReceipt,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    ClaudeCode,
    Codex,
    Copilot,
    Grok,
    Antigravity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Witness {
    pub kind: WitnessKind,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<Client>")]
    pub client: Option<Client>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkbenchId>")]
    pub observation_id: Option<WorkbenchId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Observed,
    Asserted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GapKind {
    Unsupported,
    CompletionUnknown,
    StreamInterrupted,
    CaptureTruncated,
    OutOfRoot,
    RevisionUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gap {
    pub kind: GapKind,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<u32>")]
    pub count: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssertionOutcome {
    Passed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Read,
    Edit,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestCounts {
    pub passed: u32,
    pub failed: u32,
    pub ignored: u32,
}

/// A read witnessed by the native service on the registered turn route.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpReadWitness {
    pub tool: String,
    pub arguments_sha256: Sha256Digest,
    pub scope_identity: Sha256Digest,
    #[schemars(with = "u64")]
    pub catalog_revision: crate::index_catalog::CatalogRevision,
    pub publications: crate::combined_reads::PublicationVector,
    pub result_sha256: Sha256Digest,
    pub citations: Vec<SourceLocator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<McpOutcome>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum McpOutcome {
    Completed,
    Refused { reason: McpRefusal },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpRefusal {
    Malformed,
    UnknownTool,
    ScopeOverride,
    Revoked,
    ScopeStale,
    ReadFailed,
    ReadRefused,
    ResultLimit,
}

impl McpReadWitness {
    pub const MAX_CITATIONS: usize = 64;

    fn validate(&self) -> Checked<()> {
        let refused = matches!(self.outcome, Some(McpOutcome::Refused { .. }));
        require(
            (if refused {
                self.citations.is_empty()
                    && self.tool.len() <= 96
                    && (self.tool == "<unknown>"
                        || (!self.tool.is_empty()
                            && self.tool.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                            })))
            } else {
                crate::tool_names::MCP_TOOLS.contains(&self.tool.as_str())
            }) && self.publications.validate().is_ok()
                && self.publications.first_unobserved().is_none()
                && self.citations.len() <= Self::MAX_CITATIONS,
        )?;
        for citation in &self.citations {
            citation.validate(citation.index_id)?;
            require(self.publications.members.iter().any(|member| {
                member.index_id == citation.index_id
                    && (matches!(self.tool.as_str(), "read_work" | "trail_query")
                        || member
                            .current()
                            .is_some_and(|revision| revision.token == citation.publication))
            }))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchPermissionResolution {
    Answered,
    Expired,
    Unresolved,
}

impl WorkbenchPermissionResolution {
    pub fn matches_answer(self, has_answer: bool) -> bool {
        match self {
            Self::Answered => has_answer,
            Self::Expired => !has_answer,
            Self::Unresolved => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchAgentFailureReason {
    FolderTrust,
    Permission,
    SignIn,
    UsageLimit,
    Configuration,
    AgentError,
    ExitWithoutDiagnostic,
}

impl std::fmt::Display for WorkbenchAgentFailureReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::FolderTrust => "Folder trust",
            Self::Permission => "Permission",
            Self::SignIn => "Sign-in or account",
            Self::UsageLimit => "Usage limit",
            Self::Configuration => "Configuration",
            Self::AgentError => "Agent error",
            Self::ExitWithoutDiagnostic => "Agent stopped without a diagnostic",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentDecisionChoice {
    Allow,
    Deny,
}

impl AgentDecisionChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Allow => "Allow",
            Self::Deny => "Deny",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
pub enum AgentDecisionStage {
    Prompt {
        text: Option<String>,
        choices: Vec<AgentDecisionChoice>,
        labels: Option<Vec<String>>,
    },
    Resolved {
        answer: Option<AgentDecisionChoice>,
        outcome: WorkbenchPermissionResolution,
    },
    Feedback {
        reason: WorkbenchAgentFailureReason,
        message: Option<String>,
    },
}

impl AgentDecisionStage {
    fn has_text(&self) -> bool {
        match self {
            Self::Prompt { text, labels, .. } => text.is_some() || labels.is_some(),
            Self::Feedback { message, .. } => message.is_some(),
            Self::Resolved { .. } => false,
        }
    }

    pub fn clear_text(&mut self) -> bool {
        let had_text = self.has_text();
        match self {
            Self::Prompt { text, labels, .. } => {
                *text = None;
                *labels = None;
            }
            Self::Feedback { message, .. } => *message = None,
            Self::Resolved { .. } => {}
        }
        had_text
    }

    pub fn rewrite_text(&mut self, mut rewrite: impl FnMut(&mut String) -> bool) -> bool {
        match self {
            Self::Prompt { text, labels, .. } => {
                let mut changed = text.as_mut().is_some_and(&mut rewrite);
                for label in labels.iter_mut().flatten() {
                    changed |= rewrite(label);
                }
                changed
            }
            Self::Feedback { message, .. } => message.as_mut().is_some_and(rewrite),
            Self::Resolved { .. } => false,
        }
    }

    pub fn text_matches(&self, predicate: impl Fn(&str) -> bool) -> bool {
        match self {
            Self::Prompt { text, labels, .. } => {
                text.as_deref().is_none_or(&predicate)
                    && labels
                        .as_ref()
                        .is_none_or(|labels| labels.iter().all(|label| predicate(label)))
            }
            Self::Feedback { message, .. } => message.as_deref().is_none_or(&predicate),
            Self::Resolved { .. } => true,
        }
    }

    pub fn has_safe_text(&self) -> bool {
        self.text_matches(|text| {
            !text.is_empty()
                && text.len() <= 4096
                && !text.chars().any(char::is_control)
                && !crate::workbench_packet::decision_text_has_local_path(text)
                && crate::workbench_packet::redact_agent_diagnostic(text) == text
        })
    }

    fn validate(&self) -> Checked<()> {
        require(self.has_safe_text())?;
        match self {
            Self::Prompt {
                choices, labels, ..
            } => require(
                (1..=2).contains(&choices.len())
                    && (choices.len() == 1 || choices[0] != choices[1])
                    && labels
                        .as_ref()
                        .is_none_or(|labels| labels.len() == choices.len()),
            ),
            Self::Resolved { answer, outcome } => require(outcome.matches_answer(answer.is_some())),
            Self::Feedback { .. } => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentDecision {
    pub decision_id: WorkbenchId,
    pub decision: AgentDecisionStage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Observation {
    CommandLaunch {
        execution_id: WorkbenchId,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<String>")]
        command_text: Option<String>,
    },
    CommandExit {
        execution_id: WorkbenchId,
        termination: Termination,
    },
    AgentStatement {
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<String>")]
        statement_text: Option<String>,
    },
    OutputAssertion {
        execution_id: WorkbenchId,
        check_id: WorkbenchId,
        output: SourceLocator,
        outcome: AssertionOutcome,
    },
    FileAction {
        action: Action,
        source: SourceLocator,
    },
    TestReceipt {
        execution_id: WorkbenchId,
        runner: Runner,
        completion: Completion,
        capture_state: CaptureState,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<TestCounts>")]
        counts: Option<TestCounts>,
        failing_names: Vec<String>,
    },
    CaseWitness(Box<CaseWitness>),
    McpRead(Box<McpReadWitness>),
    AgentDecision(AgentDecision),
    Gap,
    WorkspaceChange(Box<WorkspaceChange>),
    #[serde(rename = "workspace_change_coverage")]
    WorkspaceCoverage(Box<WorkspaceCoverage>),
}

impl Observation {
    fn version(&self) -> TrailVersion {
        match self {
            Self::CaseWitness(_) => TrailVersion::V2,
            Self::McpRead(read) if read.outcome.is_some() => TrailVersion::V4,
            Self::McpRead(_) => TrailVersion::V3,
            Self::AgentDecision(_) => TrailVersion::AgentDecision,
            Self::WorkspaceChange(_) | Self::WorkspaceCoverage(_) => TrailVersion::Workspace,
            _ => TrailVersion::V1,
        }
    }

    /// The source root and root-relative path a decision 88 row discloses.
    /// Grant disclosure applies the same path test it applies to locators.
    pub fn workspace_path(&self) -> Option<(SourceRootId, &str)> {
        match self {
            Self::WorkspaceChange(change) => Some((change.source_root_id, change.path.as_str())),
            Self::WorkspaceCoverage(coverage) => coverage
                .source_root_id
                .zip(coverage.write_folder.as_deref()),
            _ => None,
        }
    }

    pub fn locators(&self) -> &[SourceLocator] {
        match self {
            Self::McpRead(read) => &read.citations,
            _ => self.locator().map_or(&[], std::slice::from_ref),
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::CommandLaunch { command_text, .. } => command_text.as_deref(),
            Self::AgentStatement { statement_text } => statement_text.as_deref(),
            _ => None,
        }
    }

    fn captures_private_text(&self) -> bool {
        self.text().is_some() || matches!(self, Self::AgentDecision(row) if row.decision.has_text())
    }

    fn clear_text(&mut self) {
        match self {
            Self::CommandLaunch { command_text, .. } => *command_text = None,
            Self::AgentStatement { statement_text } => *statement_text = None,
            Self::AgentDecision(decision) => {
                decision.decision.clear_text();
            }
            _ => {}
        }
    }

    pub fn locator(&self) -> Option<&SourceLocator> {
        match self {
            Self::OutputAssertion { output, .. } => Some(output),
            Self::FileAction { source, .. } => Some(source),
            Self::CaseWitness(case) => Some(&case.fixture),
            _ => None,
        }
    }
}

/// Producer fields. Policy and durable sequence are absent from this input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrailDraft {
    pub id: WorkbenchId,
    pub index_id: IndexId,
    pub session_id: WorkbenchId,
    pub turn_id: Option<WorkbenchId>,
    pub observed_at_ms: u64,
    pub witness: Witness,
    pub status: Status,
    pub publication: Option<RevisionToken>,
    pub gaps: Vec<Gap>,
    pub event: Observation,
}

impl TrailDraft {
    pub fn validate(&self, capture: Capture) -> Checked<()> {
        self.validate_evidence(capture, self.index_id)
    }

    /// Validate against the evidence index admitted by the project scope.
    pub fn validate_evidence(&self, capture: Capture, evidence_index: IndexId) -> Checked<()> {
        if capture == Capture::Outline && self.event.captures_private_text() {
            return Err(FormatRefusal::OutlineContainsTrailText);
        }
        let witness_ok = match self.event {
            Observation::CommandLaunch { .. } | Observation::CommandExit { .. } => {
                self.status == Status::Observed
                    && matches!(
                        self.witness.kind,
                        WitnessKind::WorkbenchHost
                            | WitnessKind::ClientHook
                            | WitnessKind::ClientStream
                    )
            }
            Observation::AgentStatement { .. } => {
                self.status == Status::Asserted
                    && matches!(
                        self.witness.kind,
                        WitnessKind::Agent | WitnessKind::ClientStream
                    )
            }
            Observation::OutputAssertion { .. } => {
                self.status == Status::Observed
                    && matches!(
                        self.witness.kind,
                        WitnessKind::WorkbenchHost | WitnessKind::TypedReceipt
                    )
            }
            Observation::TestReceipt { .. } => {
                self.status == Status::Observed && self.witness.kind == WitnessKind::TypedReceipt
            }
            _ => self.status == Status::Observed && self.witness.kind != WitnessKind::Agent,
        };
        if !witness_ok {
            return Err(FormatRefusal::WitnessStatusMismatch);
        }
        if let Observation::CaseWitness(case) = &self.event {
            require(
                self.witness.kind == WitnessKind::WorkbenchHost
                    && self.witness.client.is_none()
                    && self.witness.observation_id == Some(self.id)
                    && self.turn_id.is_none()
                    && self.publication == Some(case.fixture.publication)
                    && self.gaps.is_empty(),
            )?;
            case.validate(self.id, self.index_id)?;
        }
        if let Observation::McpRead(read) = &self.event {
            require(
                self.witness.kind == WitnessKind::WorkbenchHost
                    && self.witness.client.is_some()
                    && self.witness.observation_id.is_some()
                    && self.turn_id.is_some()
                    && read
                        .publications
                        .members
                        .iter()
                        .any(|member| member.index_id == self.index_id),
            )?;
            read.validate()?;
        }
        if let Observation::AgentDecision(row) = &self.event {
            require(
                self.witness.kind == WitnessKind::WorkbenchHost
                    && self.witness.client.is_some()
                    && self.witness.observation_id.is_some()
                    && self.turn_id.is_some()
                    && self.publication.is_none(),
            )?;
            row.decision.validate()?;
        }
        if matches!(
            self.event,
            Observation::WorkspaceChange(_) | Observation::WorkspaceCoverage(_)
        ) {
            // Host observation of the write folder. It attributes nothing to
            // a client or agent, so the witness carries no client.
            require(
                self.witness.kind == WitnessKind::WorkbenchHost
                    && self.witness.client.is_none()
                    && self.witness.observation_id == Some(self.id)
                    && self.turn_id.is_some(),
            )?;
            match &self.event {
                Observation::WorkspaceChange(change) => change.validate()?,
                Observation::WorkspaceCoverage(coverage) => coverage.validate()?,
                _ => {}
            }
        }
        let has_gap = |kind| self.gaps.iter().any(|g| g.kind == kind);
        require(
            self.observed_at_ms <= MAX_JSON_INTEGER
                && (self.witness.client.is_some()
                    || self.witness.kind == WitnessKind::WorkbenchHost)
                && self.gaps.iter().all(|g| g.count != Some(0))
                && (self.publication.is_some() || has_gap(GapKind::RevisionUnavailable))
                && (!has_gap(GapKind::OutOfRoot) || !self.event.captures_private_text()),
        )?;
        if let Some(locator) = self.event.locator() {
            locator.validate(evidence_index)?;
            require(self.publication == Some(locator.publication))?;
        }
        match &self.event {
            Observation::OutputAssertion { output, .. } if output.content_sha256.is_none() => {
                Err(FormatRefusal::MissingOutputHash)
            }
            Observation::Gap => require(!self.gaps.is_empty()),
            Observation::TestReceipt {
                runner,
                completion,
                capture_state,
                ..
            } => require(
                *runner != Runner::Unknown
                    && ((*completion != Completion::Unknown
                        && *capture_state == CaptureState::Complete)
                        || !self.gaps.is_empty()),
            ),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrailEvent {
    schema: TrailVersion,
    pub id: WorkbenchId,
    pub index_id: IndexId,
    pub session_id: WorkbenchId,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkbenchId>")]
    pub turn_id: Option<WorkbenchId>,
    pub sequence: u64,
    pub observed_at_ms: u64,
    pub saved_at_ms: u64,
    pub witness: Witness,
    pub status: Status,
    pub capture: Capture,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<RevisionToken>")]
    pub publication: Option<RevisionToken>,
    pub gaps: Vec<Gap>,
    pub retention: Retention,
    pub event: Observation,
}

/// Stable key for the registry's witnessed admission gap. No path is retained.
pub fn outside_folder_observation_id(session: WorkbenchId) -> Checked<WorkbenchId> {
    let digest = crate::identity::framed_digest(
        b"airk.workbench.event-identity/1",
        &[
            crate::identity::Incarnation::from(session).as_bytes(),
            b"write-folder-outside-indexed-project",
            b"",
        ],
    );
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    crate::identity::Incarnation::from_bytes(bytes).try_into()
}

impl TrailEvent {
    pub fn is_outside_folder_observation(&self) -> bool {
        self.witness.kind == WitnessKind::WorkbenchHost
            && self.status == Status::Observed
            && self.event == Observation::Gap
            && self.gaps.iter().any(|gap| gap.kind == GapKind::OutOfRoot)
            && outside_folder_observation_id(self.session_id) == Ok(self.id)
    }

    pub fn stamp(
        input: TrailDraft,
        sequence: u64,
        now_ms: u64,
        capture: Capture,
        retention: RetentionMode,
    ) -> Checked<Self> {
        let index = input.index_id;
        Self::stamp_for_evidence(input, sequence, now_ms, capture, retention, index)
    }

    pub fn stamp_for_evidence(
        input: TrailDraft,
        sequence: u64,
        now_ms: u64,
        capture: Capture,
        retention: RetentionMode,
        evidence_index: IndexId,
    ) -> Checked<Self> {
        input.validate_evidence(capture, evidence_index)?;
        require((1..=MAX_JSON_INTEGER).contains(&sequence))?;
        Ok(Self {
            schema: input.event.version(),
            id: input.id,
            index_id: input.index_id,
            session_id: input.session_id,
            turn_id: input.turn_id,
            sequence,
            observed_at_ms: input.observed_at_ms,
            saved_at_ms: now_ms,
            witness: input.witness,
            status: input.status,
            capture,
            publication: input.publication,
            gaps: input.gaps,
            retention: retention.stamp(now_ms)?,
            event: input.event,
        })
    }

    pub fn decode(bytes: &[u8]) -> Checked<Self> {
        let row = Self::decode_envelope(bytes)?;
        row.validate()?;
        Ok(row)
    }

    fn decode_envelope(bytes: &[u8]) -> Checked<Self> {
        let schema = encoded_schema(bytes, MAX_EVENT_BYTES)?;
        if !matches!(
            schema.as_str(),
            TRAIL_SCHEMA
                | CASE_TRAIL_SCHEMA
                | MCP_TRAIL_SCHEMA
                | MCP_OUTCOME_TRAIL_SCHEMA
                | AGENT_DECISION_TRAIL_SCHEMA
                | WORKSPACE_TRAIL_SCHEMA
        ) {
            return Err(FormatRefusal::UnknownVersion);
        }
        serde_json::from_slice(bytes).map_err(|_| FormatRefusal::InvalidPayload)
    }

    pub fn schema(&self) -> &'static str {
        match self.schema {
            TrailVersion::V1 => TRAIL_SCHEMA,
            TrailVersion::V2 => CASE_TRAIL_SCHEMA,
            TrailVersion::V3 => MCP_TRAIL_SCHEMA,
            TrailVersion::V4 => MCP_OUTCOME_TRAIL_SCHEMA,
            TrailVersion::AgentDecision => AGENT_DECISION_TRAIL_SCHEMA,
            TrailVersion::Workspace => WORKSPACE_TRAIL_SCHEMA,
        }
    }

    /// Portable trail payloads: the original observations and decision 88 rows.
    pub fn is_portable(&self) -> bool {
        matches!(self.schema, TrailVersion::V1 | TrailVersion::Workspace)
    }

    pub fn has_foreign_evidence(&self) -> bool {
        self.event
            .locators()
            .iter()
            .any(|source| source.index_id != self.index_id)
            || matches!(&self.event, Observation::McpRead(read) if read.publications.members.iter()
                .any(|member| member.index_id != self.index_id))
    }

    /// Check a stored project row's structure before applying current disclosure.
    pub fn decode_project(bytes: &[u8]) -> Checked<Self> {
        let row = Self::decode_envelope(bytes)?;
        let index = row
            .event
            .locator()
            .map_or(row.index_id, |source| source.index_id);
        row.validate_evidence(index)?;
        Ok(row)
    }

    pub(super) fn validate(&self) -> Checked<()> {
        self.validate_evidence(self.index_id)
    }

    fn validate_evidence(&self, index: IndexId) -> Checked<()> {
        require(
            (1..=MAX_JSON_INTEGER).contains(&self.sequence) && self.schema == self.event.version(),
        )?;
        self.retention.validate(self.saved_at_ms)?;
        self.draft().validate_evidence(self.capture, index)
    }

    pub fn draft(&self) -> TrailDraft {
        TrailDraft {
            id: self.id,
            index_id: self.index_id,
            session_id: self.session_id,
            turn_id: self.turn_id,
            observed_at_ms: self.observed_at_ms,
            witness: self.witness.clone(),
            status: self.status,
            publication: self.publication,
            gaps: self.gaps.clone(),
            event: self.event.clone(),
        }
    }

    pub fn matches_retry(&self, input: TrailDraft, admitted: Capture) -> Checked<bool> {
        self.matches_evidence_retry(input, admitted, self.index_id)
    }

    pub fn matches_evidence_retry(
        &self,
        mut input: TrailDraft,
        admitted: Capture,
        evidence_index: IndexId,
    ) -> Checked<bool> {
        input.validate_evidence(admitted, evidence_index)?;
        let mut retained = self.draft();
        if self.capture.narrower(admitted) == Capture::Outline {
            input.event.clear_text();
            retained.event.clear_text();
        }
        Ok(input == retained)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionEvidence {
    #[serde(deserialize_with = "nullable")]
    pub termination: Option<Termination>,
    pub output_checked: bool,
}

/// Summarize one execution in durable order within its admitted scope.
pub fn execution_evidence(
    events: &[TrailEvent],
    index: IndexId,
    session: WorkbenchId,
    execution: WorkbenchId,
) -> ExecutionEvidence {
    let mut summary = ExecutionEvidence::default();
    for row in events
        .iter()
        .filter(|row| row.index_id == index && row.session_id == session)
    {
        match row.event {
            Observation::CommandExit {
                execution_id,
                termination,
            } if execution_id == execution => {
                if termination != Termination::Unknown {
                    summary.termination = Some(termination);
                }
            }
            Observation::OutputAssertion { execution_id, .. } if execution_id == execution => {
                summary.output_checked = true;
            }
            _ => {}
        }
    }
    summary
}

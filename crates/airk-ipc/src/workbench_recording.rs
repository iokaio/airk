// SPDX-License-Identifier: Apache-2.0
//! Private Workbench recording frames shared by the native service and host.
use airk_core::{
    identity::{Incarnation, Sha256Digest, framed_digest},
    service::WindowLease,
    workbench_records::{
        CaseObservation, CaseRefusal, CaseRunDeclaration, Client, Retention, WorkbenchId,
    },
};
use serde::{Deserialize, Serialize};

pub mod case_files;
mod channel;
pub use channel::{Channel, Opening, Witness};
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod client;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub use client::{authorize, connect_verified};

pub const ROLE: &str = "workbench-recording";
pub const MAX_FRAME_BYTES: usize = 65_536;
pub const CHALLENGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
pub const HOOK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Clone, Copy, Deserialize, Serialize)]
pub enum Schema {
    #[serde(rename = "airk.workbench.recording/1")]
    V1,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequestFrame {
    pub schema: Schema,
    pub id: Incarnation,
    pub request: Request,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyFrame {
    pub schema: Schema,
    pub id: Incarnation,
    pub reply: Reply,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub enum Frame {
    Request(Box<RequestFrame>),
    Reply(ReplyFrame),
}

impl RequestFrame {
    pub fn new(id: Incarnation, request: Request) -> Self {
        Self {
            schema: Schema::V1,
            id,
            request,
        }
    }
}
impl ReplyFrame {
    pub fn new(id: Incarnation, reply: Reply) -> Self {
        Self {
            schema: Schema::V1,
            id,
            reply,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Open {
        expected_instance: Incarnation,
        owner_generation: Incarnation,
        launcher_pid: u32,
        launcher_creation_filetime: FileTime,
    },
    OpenBrowserHelper {
        expected_instance: Incarnation,
        owner_generation: Incarnation,
    },
    StagePrepared {
        claim: Claim,
    },
    WorkbenchRecordingAuthorize {
        expected_instance: Incarnation,
        window_id: Incarnation,
        lease: WindowLease,
        owner_generation: Incarnation,
        authorization: Authorization,
    },
    TurnChallenge {
        challenge_id: Incarnation,
        claim_id: Incarnation,
        conversation_id: WorkbenchId,
        click_id: WorkbenchId,
    },
    RegisterTurn {
        challenge_id: Incarnation,
        process_owner_id: Incarnation,
        claim: Claim,
        admitted: Admitted,
    },
    ReadTurn {
        conversation_id: WorkbenchId,
        click_id: WorkbenchId,
        process_owner_id: Incarnation,
    },
    BindParticipant {
        session_id: WorkbenchId,
        #[serde(deserialize_with = "nullable")]
        child_id: Option<WorkbenchId>,
        client: Client,
        vendor_session_id: String,
        #[serde(deserialize_with = "nullable")]
        vendor_turn_id: Option<String>,
        #[serde(deserialize_with = "nullable")]
        vendor_child_id: Option<String>,
    },
    BindChildParticipant {
        session_id: WorkbenchId,
        child_id: WorkbenchId,
        process_owner_id: Incarnation,
        client: Client,
        vendor_session_id: String,
    },
    CloseChild {
        session_id: WorkbenchId,
        child_id: WorkbenchId,
        process_owner_id: Incarnation,
    },
    CloseTurn {
        session_id: WorkbenchId,
    },
    CheckHookMembership {
        membership_id: Incarnation,
        session_id: WorkbenchId,
        process_owner_id: Incarnation,
        #[serde(deserialize_with = "nullable")]
        child_id: Option<WorkbenchId>,
        hook_pid: u32,
        hook_creation_filetime: FileTime,
    },
    ReportHostActivity {
        binding: HostActivityBinding,
        observation: TimedHostActivity,
    },
    TurnEvidence {
        binding: HostActivityBinding,
        request: TurnEvidenceRequest,
    },
    /// Decision 88. Sent after registration and before vendor input for a
    /// turn with a write folder. The service takes the baseline snapshot.
    WorkspaceBaseline {
        binding: HostActivityBinding,
    },
    BeginCaseWitness {
        expected_instance: Incarnation,
        owner_generation: Incarnation,
        window_id: Incarnation,
        lease: WindowLease,
        declaration: Box<CaseRunDeclaration>,
    },
    FinishCaseWitness {
        run_id: WorkbenchId,
        observed: CaseObservation,
    },
    CancelCaseWitness {
        run_id: WorkbenchId,
    },
}

/// The native host alone can invoke this route on its recording stream.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TurnEvidenceRequest {
    Prepare {},
    List {},
    Call {
        id: Incarnation,
        input: TurnEvidenceInput,
        revoked: bool,
    },
    Finish {
        id: Incarnation,
        revoked: bool,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TurnEvidenceInput {
    Parameters {
        // The untagged recording frame buffers values during decoding. A
        // string preserves the source spelling across that boundary.
        json: Option<String>,
    },
    Malformed {
        frame_sha256: Sha256Digest,
    },
}

/// All four values are checked against the authenticated connection's original registration.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HostActivityBinding {
    pub conversation_id: WorkbenchId,
    pub click_id: WorkbenchId,
    pub process_owner_id: Incarnation,
    pub session_id: WorkbenchId,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TimedHostActivity {
    pub observed_at_ms: u64,
    pub activity: HostActivity,
}

/// Observations from an attested Workbench parent process. The output fact
/// covers parsed assistant text. Each decision stage is a separate observation.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostActivity {
    Launch,
    ClientOutput {
        statement: Option<String>,
        truncated: bool,
    },
    AgentDecision(airk_core::workbench_records::AgentDecision),
    Exit {
        termination: airk_core::agent_assist::receipt::Termination,
    },
    /// Decision 88. The turn's whole process tree has drained, or drain could
    /// not be confirmed. The service settles the write-folder witness.
    TreeDrained {
        confirmed: bool,
    },
}

// Leave room for worst-case JSON escaping and the frame and trail envelopes.
pub const MAX_HOST_STATEMENT_BYTES: usize = 8 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Opened {},
    PreparedStaged {},
    Authorized {},
    ChallengeReceived {},
    TurnRegistered {
        session_id: WorkbenchId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recording_index: Option<airk_core::index_catalog::IndexId>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        write_folder_outside_project: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        child_policy: Option<airk_core::agent_assist::settings::WorkbenchChildPolicy>,
    },
    ParticipantBound {},
    TurnClosed {},
    ChildClosed {},
    HookMembership {
        member: bool,
    },
    Refused {
        code: Code,
        retryable: bool,
    },
    HostActivityAccepted {
        capture: Option<airk_core::workbench_records::Capture>,
    },
    TurnEvidence {
        result: serde_json::Value,
    },
    /// `observed` is false when no baseline was taken; the trail says why.
    WorkspaceBaselineTaken {
        observed: bool,
    },
    CaseWitnessReserved {
        run_id: WorkbenchId,
        session_id: WorkbenchId,
        build: std::path::PathBuf,
        fixture: std::path::PathBuf,
    },
    CaseWitnessRecorded {
        run_id: WorkbenchId,
        saved_at_ms: u64,
        retention: Retention,
    },
    CaseWitnessCancelled {},
    CaseWitnessRefused {
        reason: CaseRefusal,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    RecordingProtocolUnsupported,
    RecordingPeerUnverified,
    RecordingPeerProofUnavailable,
    RecordingScopeStale,
    RecordingBindingMismatch,
    RecordingChallengeExpired,
    RecordingChallengeStale,
    RecordingImageUnsupported,
    RecordingProcessOutsideJob,
    RecordingCapacity,
    RecordingChildSettingsUnavailable,
    RecordingChildLimitCautionRequired,
}

impl From<Code> for Reply {
    fn from(code: Code) -> Self {
        Self::Refused {
            code,
            retryable: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub claim_id: Incarnation,
    pub conversation_id: WorkbenchId,
    pub click_id: WorkbenchId,
    pub packet_id: Incarnation,
    pub packet_sha256: Sha256Digest,
    pub read_scope_id: Sha256Digest,
    pub commitment: Commitment,
}

impl Claim {
    pub fn key(self) -> (WorkbenchId, WorkbenchId) {
        (self.conversation_id, self.click_id)
    }

    pub fn matches_prepared(self, owner: Incarnation) -> bool {
        self.commitment
            == Commitment::prepared(owner, self.claim_id, self.packet_id, self.packet_sha256)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Commitment {
    Transfer { claim_transfer_sha256: Sha256Digest },
    Prepared { prepared_sha256: Sha256Digest },
}

impl Commitment {
    pub fn prepared(
        owner: Incarnation,
        claim_id: Incarnation,
        packet_id: Incarnation,
        packet_sha256: Sha256Digest,
    ) -> Self {
        Self::Prepared {
            prepared_sha256: framed_digest(
                b"airk.workbench.recording-prepared/1",
                &[
                    owner.as_bytes(),
                    claim_id.as_bytes(),
                    packet_id.as_bytes(),
                    packet_sha256.as_bytes(),
                ],
            ),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Authorization {
    Transfer {
        claim: Claim,
    },
    Prepared {
        conversation_id: WorkbenchId,
        click_id: WorkbenchId,
        packet_id: Incarnation,
        packet_sha256: Sha256Digest,
        read_scope_id: Sha256Digest,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Admitted {
    pub client: Client,
    pub working_directory: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only_turn: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub capture_child_policy: bool,
    #[serde(deserialize_with = "nullable")]
    pub expected_vendor_session_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct FileTime(pub u64);

#[cfg(target_os = "linux")]
impl FileTime {
    /// The existing wire slot is mandatory and nonzero. The separately
    /// retained pidfd, never this value, authenticates the Linux process.
    pub const LINUX_PIDFD: Self = Self(1);
}

impl TryFrom<String> for FileTime {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let time = value.parse::<u64>().map_err(|_| "invalid FILETIME")?;
        if time == 0 || time.to_string() != value {
            return Err("invalid FILETIME");
        }
        Ok(Self(time))
    }
}

impl From<FileTime> for String {
    fn from(value: FileTime) -> Self {
        value.0.to_string()
    }
}

fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(input)
}

// SPDX-License-Identifier: Apache-2.0
use super::{
    acp, agent_feedback,
    claims::{BINDING_MISMATCH, Claims, Refusal, TurnKey},
    claude::{self, Event, Launch, Link},
    codex, evidence_mcp, permission_material,
    preview::{self, Previews},
    protocol::{
        Cursor, EditMode, History, OWNER_LEASE_MS, OWNER_PROTOCOL, OwnerKind, Phase, Receipt,
        Request, RequestFrame, SendTurn, StopStatus, Terminal, TurnKind, TurnSnapshot, Uncertain,
        new_id,
    },
    recording::{self, RecordedTurn, Recorder},
};
use crate::contract::{
    MAX_BUFFERED_EVENT_BYTES, MAX_BUFFERED_EVENTS, MAX_REQUEST_FRAME_BYTES,
    MAX_RESPONSE_FRAME_BYTES,
    workbench_admission::{
        MAX_CLAIM_TTL_MS, WorkbenchAdmissionBinding, WorkbenchAdmissionControl,
        native_claim_clock_ms,
    },
    workbench_owner::{
        WorkbenchBilling, WorkbenchFeedbackField, WorkbenchFeedbackForm, WorkbenchFeedbackKind,
        WorkbenchFeedbackKindForm, WorkbenchFeedbackRedaction, WorkbenchFeedbackResult,
        WorkbenchFeedbackReview, WorkbenchFeedbackSubmit, WorkbenchOwnerOutcome,
        WorkbenchPrepareTurn,
    },
};
use crate::feedback::OwnerSubmission;
use airk_core::{
    agent_assist::settings::workbench_permissions::{
        AgentCli, PermissionLevel, PermissionQuery, PermissionReview, PermissionUpdate,
    },
    combined_reads::{QualifiedOrigin, SelectedScopeObservation},
    identity::Incarnation,
    scoped_reads::SelectionOwnerKind,
    service_events::workbench_lifecycle::WorkbenchAgentFailureReason as FailureReason,
    workbench::ConversationScope,
    workbench_packet::{MAX_TURN_REQUEST_JSON_BYTES, TurnRequest},
    workbench_records::{AgentDecision, AgentDecisionStage},
};
use airk_ipc::frame::{read_frame_limited, write_frame_limited};
use airk_ipc::workbench_recording::Code as RecordingRefusal;
use serde_json::{Value, json};
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
use std::{
    collections::{BTreeMap, VecDeque},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
#[cfg(windows)]
use windows_sys::Win32::System::{
    Console::GetConsoleProcessList, Pipes::GetNamedPipeServerProcessId,
    RemoteDesktop::ProcessIdToSessionId,
};

mod browser;
mod children;
mod help_chat;
pub(crate) use browser::open_browser;

const MAX_TURNS: usize = 32;
const TICK: Duration = Duration::from_millis(20);
const ACK_LIMIT: Duration = Duration::from_secs(15);
const DRAIN_LIMIT: Duration = Duration::from_millis(250);
const COMPLETED_EOF_LIMIT: Duration = Duration::from_secs(1);
// Leave room in the owner reply channel for other completed requests.
const MAX_QUEUED_SEND_REPLIES: usize = 4;
const DIAGNOSTIC_DRAIN_LIMIT: Duration = Duration::from_millis(250);

/// The native owner supplies the confirmed preview, live 1A observation and
/// admitted origins independently of the Send frame.
struct Prepared {
    launch: Launch,
    confirmed: TurnRequest,
    conversation: ConversationScope,
    current_scope: SelectedScopeObservation,
    origins: Vec<QualifiedOrigin>,
    adapter_version: String,
    destination: String,
}

type NativeAdmission<'a> = dyn Fn(TurnKey) -> Result<Prepared, Refusal> + Sync + 'a;

struct PreviewAdapter {
    binding: fn(&WorkbenchPrepareTurn) -> Result<WorkbenchAdmissionBinding, Refusal>,
    launch: fn(&WorkbenchAdmissionBinding) -> Result<Launch, Refusal>,
}

struct PreparedFeedback {
    review_id: Incarnation,
    review: crate::feedback::form::Review,
    duplicate_warning: bool,
}

struct FeedbackDelivery {
    request_id: Incarnation,
    result: mpsc::Receiver<(PreparedFeedback, OwnerSubmission)>,
}

fn pending_packet_owner(_: TurnKey) -> Result<Prepared, Refusal> {
    Err(BINDING_MISMATCH)
}

fn refusal(code: Refusal) -> Value {
    json!({"status":"refused","code":code,"retryable":false})
}

fn reply(id: Incarnation, outcome: Value) -> Value {
    json!({"id":id,"outcome":outcome})
}

#[cfg(windows)]
pub(super) fn open() -> u8 {
    let Ok((input, output)) = airk_process::private_stdio::private_streams() else {
        return 1;
    };
    let Ok(owner) = airk_process::client_owner::observe() else {
        return 1;
    };
    let Some(peer) = matched_pipe_peer(pipe_server(&input), pipe_server(&output)) else {
        return 1;
    };
    let Some(launcher) = owner.windows_launcher(peer) else {
        return 1;
    };
    if !airk_ipc::endpoint::process_handle_user(launcher)
        .and_then(|actual| Ok(actual == airk_ipc::endpoint::current_user()?))
        .unwrap_or(false)
        || owner.exited()
    {
        return 1;
    }
    // The independent browser helper uses a retained control connection.
    let Ok(mut host) = Host::with_channel(OwnerChannel::NativeStdio(peer), &pending_packet_owner)
    else {
        return 8;
    };
    #[cfg(feature = "test-support")]
    if super::standalone_canary::begin().is_err() {
        return 8;
    }
    let code = serve(input, output, &mut host, || !owner.exited());
    #[cfg(feature = "test-support")]
    if super::standalone_canary::finish().is_err() {
        return 8;
    }
    code
}

#[cfg(windows)]
fn pipe_server(stream: &impl AsRawHandle) -> Option<u32> {
    let mut peer = 0;
    // SAFETY: the caller holds a live handle and peer is writable storage.
    let observed = unsafe { GetNamedPipeServerProcessId(stream.as_raw_handle(), &mut peer) };
    (observed != 0).then_some(peer)
}

#[cfg(windows)]
fn matched_pipe_peer(input: Option<u32>, output: Option<u32>) -> Option<u32> {
    let peer = input?;
    (peer != 0 && peer != std::process::id() && output == Some(peer)).then_some(peer)
}

enum OwnerChannel {
    #[cfg(windows)]
    NativeStdio(u32),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    NativeStdio(airk_process::unix_peer::UnixPeer),
    BrowserHelper,
    #[cfg(all(test, windows))]
    Fixture(OwnerKind),
}

impl OwnerChannel {
    fn accepts(&self, kind: OwnerKind) -> bool {
        match self {
            Self::NativeStdio(_) if kind == OwnerKind::VscodePanel => true,
            Self::NativeStdio(peer) if kind == OwnerKind::TerminalConsole => {
                shares_terminal_console(peer)
            }
            Self::NativeStdio(_) => false,
            Self::BrowserHelper => kind == OwnerKind::BrowserPage,
            #[cfg(all(test, windows))]
            Self::Fixture(expected) => kind == *expected,
        }
    }

    fn binding_live(&self, kind: Option<OwnerKind>) -> bool {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Self::NativeStdio(peer) = self
            && !peer.image_is_current()
        {
            return false;
        }
        match (self, kind) {
            (Self::NativeStdio(peer), Some(OwnerKind::TerminalConsole)) => {
                shares_terminal_console(peer)
            }
            _ => true,
        }
    }
}

#[cfg(windows)]
fn shares_terminal_console(launcher: &u32) -> bool {
    let launcher = *launcher;
    let mut session = 0;
    // SAFETY: the PID belongs to the retained pipe launcher, and session is writable.
    if unsafe { ProcessIdToSessionId(launcher, &mut session) } == 0 || session == 0 {
        return false;
    }

    let member = |processes: &mut [u32]| {
        // SAFETY: Windows receives a writable array with the stated number of elements.
        unsafe { GetConsoleProcessList(processes.as_mut_ptr(), processes.len() as u32) as usize }
    };
    let includes_both = |processes: &[u32], count| {
        processes.get(..count).is_some_and(|reported| {
            reported.contains(&launcher) && reported.contains(&std::process::id())
        })
    };

    // The host must inherit the console. Attaching to an arbitrary console
    // here would manufacture the proof the owner handshake is meant to check.
    let mut processes = [0; 64];
    let count = member(&mut processes);
    if count <= processes.len() {
        return includes_both(&processes, count);
    }
    if count > 65_536 {
        return false;
    }
    let mut processes = vec![0; count];
    let count = member(&mut processes);
    includes_both(&processes, count)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn open() -> u8 {
    use airk_process::{private_stdio::private_streams, unix_peer::UnixPeer};
    let Ok((input, output)) = private_streams() else {
        return 1;
    };
    let Ok(launcher) = UnixPeer::from_inherited_parent(&input) else {
        return 1;
    };
    let Ok(writer) = UnixPeer::from_inherited_parent(&output) else {
        return 1;
    };
    // SAFETY: getppid is a native observation of this exact child.
    if launcher.pid() != unsafe { libc::getppid() } as u32
        || !launcher.same_live_process(&writer)
        || !std::env::current_exe()
            .and_then(|path| path.canonicalize())
            .ok()
            .zip(launcher.image_path().canonicalize().ok())
            .is_some_and(|(expected, actual)| expected == actual)
        || !launcher.image_is_current()
    {
        return 1;
    }
    let Ok(mut host) =
        Host::with_channel(OwnerChannel::NativeStdio(launcher), &pending_packet_owner)
    else {
        return 8;
    };
    serve(input, output, &mut host, || true)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn shares_terminal_console(launcher: &airk_process::unix_peer::UnixPeer) -> bool {
    use std::{fs::File, os::fd::AsRawFd};
    let Ok(terminal) = File::open("/dev/tty") else {
        return false;
    };
    // SAFETY: tcgetpgrp reads the retained tty, and getpgrp reads this process.
    let (foreground, own_group) =
        unsafe { (libc::tcgetpgrp(terminal.as_raw_fd()), libc::getpgrp()) };
    foreground > 1 && foreground == own_group && launcher.in_group(foreground as u32)
}

fn serve(
    mut input: impl Read + Send + 'static,
    mut output: impl Write + Send + 'static,
    host: &mut Host<'_>,
    owner_live: impl Fn() -> bool,
) -> u8 {
    let (requests, inbox) = mpsc::sync_channel(16);
    let (replies, outbox) = mpsc::sync_channel(8);
    let (writer_failure, writer_state) = mpsc::channel();
    if thread::Builder::new()
        .name("workbench-owner-input".into())
        .spawn(move || {
            while let Ok(Some(request)) =
                read_frame_limited::<_, RequestFrame>(&mut input, MAX_REQUEST_FRAME_BYTES)
            {
                if requests.send(request).is_err() {
                    break;
                }
            }
        })
        .is_err()
        || thread::Builder::new()
            .name("workbench-owner-output".into())
            .spawn(move || {
                for value in outbox {
                    if write_frame_limited(&mut output, &value, MAX_RESPONSE_FRAME_BYTES).is_err() {
                        let _ = writer_failure.send(());
                        break;
                    }
                }
            })
            .is_err()
    {
        return 8;
    }

    loop {
        let now = Instant::now();
        if !owner_live() || !host.binding_live() || writer_state.try_recv().is_ok() {
            host.close(now, true);
        }
        host.tick(now);
        let mut disconnected = host
            .outcomes
            .drain(..)
            .any(|value| replies.try_send(value).is_err());
        match inbox.recv_timeout(TICK) {
            Ok(frame) if !disconnected => {
                let now = Instant::now();
                if !owner_live() || !host.binding_live() {
                    host.close(now, true);
                    continue;
                }
                let id = frame.id;
                #[cfg(all(windows, debug_assertions, feature = "test-support"))]
                let observation =
                    super::i4_observation::OwnerFrame::capture(&frame, &host.claims, now);
                if let Some(value) = host.request(frame, now) {
                    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
                    if let Some(observation) = observation {
                        observation.finish(&value, &host.claims);
                    }
                    disconnected = replies.try_send(reply(id, value)).is_err();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                host.close(Instant::now(), true);
                // A disconnected channel returns immediately from recv_timeout.
                if !host.settled() {
                    thread::park_timeout(TICK);
                }
            }
            _ => {}
        }
        if disconnected {
            host.close(Instant::now(), true);
        }
        if host.closed && host.settled() {
            drop(replies);
            let _ = writer_state.recv_timeout(Duration::from_millis(100));
            return 0;
        }
    }
}

struct PermissionContext {
    root: Option<PathBuf>,
    instance: Option<Incarnation>,
    reader: fn(&PermissionContext, PermissionQuery) -> Result<PermissionReview, Refusal>,
}

impl PermissionContext {
    fn review_permission(&self, query: PermissionQuery) -> Result<PermissionReview, Refusal> {
        (self.reader)(self, query)
    }

    fn permission_for_launch(
        &self,
        adapter: &str,
        mode: EditMode,
        expected_revision: Option<&str>,
        launching: bool,
    ) -> Result<Option<String>, Refusal> {
        let level = match mode {
            EditMode::ReadOnly => return Ok(None),
            EditMode::FullAccess => PermissionLevel::FullAccess,
            EditMode::Automatic => PermissionLevel::Automatic,
            EditMode::AskBeforeEditing => PermissionLevel::AskBeforeEditing,
        };
        let agent = AgentCli::parse_id(adapter).ok_or("workbench_route_unavailable")?;
        let review = self.review_permission(PermissionQuery {
            agent,
            draft: Some(level),
        })?;
        if launching && review.acknowledgement_required {
            return Err(super::permissions::ACK_REQUIRED);
        }
        if expected_revision.is_some_and(|rev| rev != review.policy.settings_revision) {
            return Err("settings_revision_changed");
        }
        // Older callers have no reviewed preference revision. They may only
        // select a mode at least as strict as the owner's current choice.
        if review.effective != Some(level)
            || (expected_revision.is_none()
                && review
                    .policy
                    .requested(None)
                    .level
                    .nearest_supported(&[level])
                    .is_none())
        {
            return Err("workbench_edit_mode_unavailable");
        }
        Ok(Some(review.policy.settings_revision))
    }

    fn read_owner_permission(&self, query: PermissionQuery) -> Result<PermissionReview, Refusal> {
        let root = self
            .root
            .clone()
            .or_else(help_chat::installed_runtime)
            .ok_or(super::permissions::UNAVAILABLE)?;
        let instance = self.instance;
        // Browser helpers run on a Tokio runtime. Keep the synchronous I1 client
        // off that runtime just as the private Help reader does.
        thread::spawn(move || super::permissions::review(&root, instance, query))
            .join()
            .map_err(|_| super::permissions::UNAVAILABLE)?
    }
}

struct PendingSend {
    requests: Vec<Incarnation>,
    input: SendTurn,
    prior: TurnKey,
    deadline: Instant,
}

impl PendingSend {
    fn respond(self, result: &Value, outcomes: &mut Vec<Value>) {
        for request in self.requests {
            outcomes.push(reply(request, result.clone()));
        }
    }
}

struct Host<'a> {
    owner_id: Incarnation,
    channel: OwnerChannel,
    bound_kind: Option<OwnerKind>,
    lease: Instant,
    closed: bool,
    expired: bool,
    admission: &'a NativeAdmission<'a>,
    claims: Claims,
    previews: Previews,
    preview_adapter: PreviewAdapter,
    picker: fn() -> Vec<crate::contract::workbench_owner::WorkbenchClientCapability>,
    recording: Result<Option<Recorder>, RecordingRefusal>,
    help_root: Option<PathBuf>,
    permission_instance: Option<Incarnation>,
    permission_reader: fn(&PermissionContext, PermissionQuery) -> Result<PermissionReview, Refusal>,
    permission_writer:
        fn(&Path, Option<Incarnation>, PermissionUpdate) -> Result<PermissionReview, Refusal>,
    reviewed_permissions: BTreeMap<String, (String, Incarnation)>,
    reviewed_skills: BTreeMap<(String, String), String>,
    #[cfg(all(windows, test))]
    isolated_profiles: Option<crate::agents::skills::Profiles>,
    recording_claims:
        BTreeMap<TurnKey, Result<airk_ipc::workbench_recording::Claim, RecordingRefusal>>,
    turns: BTreeMap<TurnKey, Turn>,
    pending_sends: BTreeMap<Incarnation, PendingSend>,
    outcomes: Vec<Value>,
    feedback: Option<PreparedFeedback>,
    feedback_delivery: Option<FeedbackDelivery>,
    feedback_submit: fn(&crate::feedback::form::Review, Option<&str>) -> OwnerSubmission,
    #[cfg(windows)]
    browser_feedback: crate::feedback::browser::BrowserFeedback,
}

impl<'a> Host<'a> {
    #[cfg(all(test, windows))]
    fn new(kind: OwnerKind, admission: &'a NativeAdmission<'a>) -> Result<Self, Refusal> {
        let mut host = Self::with_channel(OwnerChannel::Fixture(kind), admission)?;
        host.permission_reader = tests::fixture_permission;
        Ok(host)
    }

    fn with_channel(
        channel: OwnerChannel,
        admission: &'a NativeAdmission<'a>,
    ) -> Result<Self, Refusal> {
        let owner_id = new_id()?;
        Ok(Self {
            owner_id,
            recording: if matches!(channel, OwnerChannel::BrowserHelper) {
                Err(RecordingRefusal::RecordingPeerUnverified)
            } else {
                Ok(None)
            },
            recording_claims: BTreeMap::new(),
            help_root: None,
            permission_instance: None,
            permission_reader: PermissionContext::read_owner_permission,
            permission_writer: super::permissions::update,
            reviewed_permissions: BTreeMap::new(),
            reviewed_skills: BTreeMap::new(),
            #[cfg(all(windows, test))]
            isolated_profiles: None,
            channel,
            bound_kind: None,
            lease: Instant::now() + Duration::from_millis(OWNER_LEASE_MS),
            closed: false,
            expired: false,
            admission,
            claims: Claims::default(),
            previews: Previews::default(),
            preview_adapter: PreviewAdapter {
                binding: preview::binding,
                launch: claude::native_launch,
            },
            picker: || acp::picker_clients(Some(super::auth::check)),
            turns: BTreeMap::new(),
            pending_sends: BTreeMap::new(),
            outcomes: Vec::new(),
            feedback: None,
            feedback_delivery: None,
            feedback_submit: crate::feedback::submit_owner,
            #[cfg(windows)]
            browser_feedback: Default::default(),
        })
    }

    fn binding_live(&self) -> bool {
        self.channel.binding_live(self.bound_kind)
    }

    fn deadline(&self) -> Option<Instant> {
        (!self.channel.accepts(OwnerKind::BrowserPage) && self.feedback_delivery.is_none())
            .then_some(self.lease)
    }

    fn selection_owner(&self) -> Result<SelectionOwnerKind, Refusal> {
        match self.bound_kind {
            Some(OwnerKind::BrowserPage) => Ok(SelectionOwnerKind::Admin),
            Some(OwnerKind::VscodePanel | OwnerKind::TerminalConsole) => {
                Ok(SelectionOwnerKind::Window)
            }
            None => Err("workbench_owner_unverified"),
        }
    }

    fn skills(
        &mut self,
        agent: AgentCli,
        change: Option<airk_core::workbench_skills::SkillChange>,
    ) -> Result<Value, Refusal> {
        use crate::agents::skills;
        use airk_core::workbench_skills::SkillAction;
        let state = self.permission_root()?;
        #[cfg(all(windows, test))]
        let profile = self
            .isolated_profiles
            .clone()
            .map(Ok)
            .unwrap_or_else(skills::Profiles::current);
        #[cfg(not(all(windows, test)))]
        let profile = skills::Profiles::current();
        let refused = |skill_error| outcome(WorkbenchOwnerOutcome::SkillRefused { skill_error });
        let profiles = match profile {
            Ok(profiles) => profiles,
            Err(error) => return refused(skills::failure(error)),
        };
        let inventory = if let Some(change) = change {
            if self.bound_kind == Some(OwnerKind::BrowserPage)
                && change.action == SkillAction::Restore
            {
                return Err("workbench_skill_restore_requires_native_owner");
            }
            if self
                .reviewed_skills
                .remove(&(agent.id().into(), change.skill.clone()))
                .as_deref()
                != Some(&change.expected_revision)
            {
                return refused(airk_core::workbench_skills::SkillFailure::refused(
                    "workbench_skill_revision_changed",
                    "Skill revision changed. Review the target again.",
                ));
            }
            skills::apply(&profiles, &state, &change, super::skill_executable)
        } else {
            skills::inventory(&profiles, &state, agent, super::skill_executable)
        };
        let inventory = match inventory {
            Ok(inventory) => inventory,
            Err(error) => return refused(skills::failure(error)),
        };
        self.reviewed_skills.retain(|(id, _), _| id != agent.id());
        for row in &inventory.skills {
            self.reviewed_skills
                .insert((agent.id().into(), row.skill.clone()), row.revision.clone());
        }
        outcome(WorkbenchOwnerOutcome::SkillsReviewed { inventory })
    }

    fn permission_root(&self) -> Result<PathBuf, Refusal> {
        self.help_root
            .clone()
            .or_else(help_chat::installed_runtime)
            .ok_or(super::permissions::UNAVAILABLE)
    }

    fn permission_context(&self) -> PermissionContext {
        PermissionContext {
            root: self.help_root.clone(),
            instance: self.permission_instance,
            reader: self.permission_reader,
        }
    }

    fn review_permission(&self, query: PermissionQuery) -> Result<PermissionReview, Refusal> {
        self.permission_context().review_permission(query)
    }

    fn offer_permission(
        &mut self,
        mut review: PermissionReview,
    ) -> Result<PermissionReview, Refusal> {
        let token = new_id()?;
        self.reviewed_permissions.insert(
            review.policy.agent.id().into(),
            (review.policy.settings_revision.clone(), token),
        );
        review.action_token = Some(token);
        Ok(review)
    }

    fn change_permission(&mut self, update: PermissionUpdate) -> Result<Value, Refusal> {
        let agent = update.agent.id();
        let token = update
            .action_token
            .ok_or("workbench_permission_review_expired")?;
        if !self
            .reviewed_permissions
            .get(agent)
            .is_some_and(|(revision, offered)| {
                revision == &update.expected_revision && *offered == token
            })
        {
            return Err("workbench_permission_review_expired");
        }
        self.reviewed_permissions.remove(agent);
        let root = self.permission_root()?;
        let instance = self.permission_instance;
        let writer = self.permission_writer;
        let review = thread::spawn(move || writer(&root, instance, update))
            .join()
            .map_err(|_| super::permissions::UNAVAILABLE)??;
        self.reviewed_permissions.clear();
        let review = self.offer_permission(review)?;
        self.previews = Previews::default();
        outcome(WorkbenchOwnerOutcome::PermissionReviewed { review })
    }

    fn recorder(&self) -> Option<&Recorder> {
        self.recording.as_ref().ok().and_then(Option::as_ref)
    }

    fn settled(&self) -> bool {
        #[cfg(windows)]
        if !self.browser_feedback.settled() {
            return false;
        }
        self.feedback_delivery.is_none()
            && self.pending_sends.is_empty()
            && self
                .turns
                .values()
                .all(|turn| !turn.active() && !matches!(turn.recorded, Ok(Some(_))))
    }

    fn tick(&mut self, now: Instant) {
        self.poll_feedback(now);
        if !self.closed && self.deadline().is_some_and(|deadline| now >= deadline) {
            self.expired = true;
            self.close(now, true);
        }
        self.claims.expire(now);
        let recorder = self.recording.as_ref().ok().and_then(Option::as_ref);
        for turn in self.turns.values_mut() {
            turn.tick_tree(now, &mut self.outcomes, recorder);
            turn.observe_recording(recorder);
        }
        self.poll_pending_sends(now);
    }

    fn close(&mut self, now: Instant, owner_lost: bool) {
        self.closed = true;
        let code = if self.expired {
            "workbench_owner_expired"
        } else {
            "workbench_owner_closed"
        };
        for pending in std::mem::take(&mut self.pending_sends).into_values() {
            pending.respond(&refusal(code), &mut self.outcomes);
        }
        self.claims.close();
        self.previews.clear();
        self.feedback = None;
        #[cfg(windows)]
        self.browser_feedback.close();
        for turn in self.turns.values_mut().filter(|turn| turn.active()) {
            turn.stop(now, owner_lost, &mut self.outcomes);
        }
    }

    fn request(&mut self, frame: RequestFrame, now: Instant) -> Option<Value> {
        let Ok(request) = serde_json::from_str::<Request>(frame.request.get()) else {
            return Some(refusal("workbench_invalid_request"));
        };
        if !self.closed && self.deadline().is_some_and(|deadline| now >= deadline) {
            self.expired = true;
            self.close(now, true);
        }
        if self.closed {
            return Some(refusal(
                if matches!(request, Request::DecidePermission { .. }) {
                    "workbench_permission_stale"
                } else if self.expired {
                    "workbench_owner_expired"
                } else {
                    "workbench_owner_closed"
                },
            ));
        }
        if self.bound_kind.is_none() {
            return Some(match request {
                Request::Hello {
                    protocol: OWNER_PROTOCOL,
                    owner_kind,
                } if self.channel.accepts(owner_kind) => {
                    self.bound_kind = Some(owner_kind);
                    if let OwnerChannel::NativeStdio(peer) = &self.channel {
                        #[cfg(windows)]
                        let peer = *peer;
                        self.recording = recording::socket_peer_attestation()
                            .map(|()| Recorder::start(self.owner_id, peer));
                    }
                    self.lease = now + Duration::from_millis(OWNER_LEASE_MS);
                    let lease_ms = self.deadline().map_or(0, |_| OWNER_LEASE_MS);
                    json!({"status":"hello","protocol":OWNER_PROTOCOL,"owner_id":self.owner_id,"lease_ms":lease_ms})
                }
                Request::Hello {
                    protocol: OWNER_PROTOCOL,
                    ..
                } => refusal("workbench_owner_unverified"),
                Request::RenewOwner {} => refusal("workbench_owner_renew_invalid"),
                Request::DecidePermission { .. } => refusal("workbench_permission_stale"),
                _ => refusal("workbench_protocol_mismatch"),
            });
        }

        let result = match request {
            Request::Hello { .. } => Err("workbench_protocol_mismatch"),
            Request::RenewOwner {} if self.bound_kind == Some(OwnerKind::BrowserPage) => {
                Err("workbench_owner_renew_invalid")
            }
            Request::RenewOwner {} => {
                self.lease = now + Duration::from_millis(OWNER_LEASE_MS);
                Ok(json!({"status":"owner_renewed","lease_ms":OWNER_LEASE_MS}))
            }
            Request::Capabilities {} => {
                let mut clients = (self.picker)();
                let instance = self.permission_instance;
                if let Ok(root) = self.permission_root()
                    && let Ok(Ok(document)) = thread::spawn(move || {
                        super::permissions::document(
                            &root,
                            instance,
                            airk_core::service::ControlMethod::AgentSettings {
                                section: String::new(),
                            },
                        )
                    })
                    .join()
                {
                    for client in &mut clients {
                        client.permission =
                            AgentCli::parse_id(&client.adapter_id).and_then(|agent| {
                                super::permissions::resolve(&document, agent, None).ok()
                            });
                        if let Some(review) = client.permission.take() {
                            client.permission = self.offer_permission(review).ok();
                        }
                    }
                }
                for client in &mut clients {
                    if client.permission.is_none() && client.available {
                        client.edit_modes.retain(|mode| *mode == EditMode::ReadOnly);
                        client.available = !client.edit_modes.is_empty();
                        client.children_available = false;
                        let reason =
                            "Owner permission settings unavailable. Refresh before editing.";
                        client.status_label = Some(match client.status_label.take() {
                            Some(status) => format!("{status} {reason}"),
                            None => reason.into(),
                        });
                    }
                }
                if self.bound_kind == Some(OwnerKind::BrowserPage) || self.recorder().is_none() {
                    for client in &mut clients {
                        client.children_available = false;
                    }
                }
                outcome(WorkbenchOwnerOutcome::Capabilities { clients })
            }
            Request::ReviewSkills { agent } => self.skills(agent, None),
            Request::ChangeSkill(change) => self.skills(change.agent, Some(change)),
            Request::ReviewPermission(query) => self.review_permission(query).and_then(|review| {
                let review = self.offer_permission(review)?;
                outcome(WorkbenchOwnerOutcome::PermissionReviewed { review })
            }),
            Request::UpdatePermission(update) => self.change_permission(update),
            Request::PrepareTurn(input) => self.preview(*input),
            Request::WorkbenchAdmissionClaim(control) => {
                self.admission_claim(*control, &frame.request, now)
            }
            Request::Send(send) => return self.request_send(frame.id, *send, now),
            Request::Read {
                conversation_id,
                click_id,
                cursor,
            } => self
                .turns
                .get(&(conversation_id, click_id))
                .ok_or("workbench_turn_not_found")
                .and_then(|turn| {
                    let mut result = turn.read(cursor)?;
                    if turn.registered_recording
                        && let Some(address) = self
                            .recorder()
                            .and_then(|recorder| recorder.address(&turn.snapshot.receipt))
                    {
                        result["turn"]["recording_address"] = json!(address);
                    }
                    Ok(result)
                }),
            Request::DecidePermission {
                conversation_id,
                click_id,
                permission_id,
                choice_id,
            } => {
                let decision = self
                    .turns
                    .get_mut(&(conversation_id, click_id))
                    .ok_or("workbench_permission_stale")
                    .and_then(|turn| {
                        turn.answer_human(
                            frame.id,
                            permission_id,
                            &choice_id,
                            now,
                            &mut self.outcomes,
                        )
                    });
                return decision.err().map(refusal);
            }
            Request::Stop {
                conversation_id,
                click_id,
                child_id: None,
            } if self
                .pending_sends
                .get(&conversation_id)
                .is_some_and(|pending| pending.input.click_id == click_id) =>
            {
                let pending = self
                    .pending_sends
                    .remove(&conversation_id)
                    .expect("queued Send");
                self.claims.take((conversation_id, click_id), now);
                self.recording_claims.remove(&(conversation_id, click_id));
                pending.respond(&refusal("workbench_send_stopped"), &mut self.outcomes);
                Err("workbench_send_stopped")
            }
            Request::Stop {
                conversation_id,
                click_id,
                child_id,
            } => self
                .turns
                .get_mut(&(conversation_id, click_id))
                .ok_or("workbench_turn_not_found")
                .and_then(|turn| {
                    if let Some(child) = child_id {
                        return turn
                            .children
                            .as_mut()
                            .ok_or("workbench_child_authority_refused")?
                            .stop_child(&turn.snapshot.receipt, child, now, &mut self.outcomes);
                    }
                    turn.stop(now, false, &mut self.outcomes);
                    Ok(turn.reply())
                }),
            #[cfg(windows)]
            Request::FeedbackRequestReview { review_id } if self.is_browser_feedback_owner() => {
                self.browser_feedback
                    .request_review(review_id, now)
                    .and_then(outcome)
            }
            #[cfg(windows)]
            Request::FeedbackStatus { review_id } if self.is_browser_feedback_owner() => self
                .browser_feedback
                .status(review_id, now)
                .and_then(outcome),
            Request::FeedbackRequestReview { .. } | Request::FeedbackStatus { .. } => {
                Err("feedback_owner_unverified")
            }
            Request::FeedbackPrepare(input) => self.feedback_prepare(*input, now),
            Request::FeedbackSubmit(input) => {
                return self.start_feedback(frame.id, *input).err().map(refusal);
            }
            Request::FeedbackDiscard {} => self.feedback_idle().map(|()| {
                self.feedback = None;
                json!({"status":"feedback_discarded"})
            }),
            Request::ProjectDisposition { .. } => Err("workbench_disposition_window_required"),
            Request::FeedbackForm {} => self.feedback_form(),
            Request::CloseOwner {} => {
                self.close(now, true);
                Ok(json!({"status":"owner_closed"}))
            }
        };
        Some(result.unwrap_or_else(refusal))
    }

    fn is_browser_feedback_owner(&self) -> bool {
        cfg!(windows)
            && matches!(self.channel, OwnerChannel::BrowserHelper)
            && self.bound_kind == Some(OwnerKind::BrowserPage)
    }

    fn feedback_prepare(
        &mut self,
        draft: airk_core::workbench_owner::WorkbenchFeedbackDraft,
        _now: Instant,
    ) -> Result<Value, Refusal> {
        let browser = self.is_browser_feedback_owner();
        let client = if browser {
            #[cfg(windows)]
            self.browser_feedback.invalidate()?;
            "AIRK browser"
        } else {
            self.feedback_idle()?;
            "VS Code"
        };
        self.feedback = None;
        let kind: WorkbenchFeedbackKind = draft.kind;
        let review =
            crate::feedback::prepare_owner(draft, client).map_err(|_| "feedback_invalid")?;
        let review_id = new_id()?;
        let (title, body) = review.checked_payload().ok_or("feedback_invalid")?;
        let result = WorkbenchFeedbackReview {
            review_id,
            kind,
            destination: review.tracker().repository(),
            notice: crate::feedback::form::NOTICE.into(),
            title: title.into(),
            body: body.into(),
            title_bytes: title.len() as u64,
            body_bytes: body.len() as u64,
            review_sha256: review.digest(),
            redactions: review
                .redactions()
                .iter()
                .map(|item| WorkbenchFeedbackRedaction {
                    field: item.field.into(),
                    rule: item.rule,
                })
                .collect(),
            tracker_url: review.tracker().new_issue(),
            prefill_url: if browser { None } else { review.prefill() },
        };
        if browser {
            #[cfg(windows)]
            self.browser_feedback.prepare(review_id, review, _now);
        } else {
            self.feedback = Some(PreparedFeedback {
                review_id,
                review,
                duplicate_warning: false,
            });
        }
        outcome(WorkbenchOwnerOutcome::FeedbackPrepared {
            review: Box::new(result),
        })
    }

    fn feedback_form(&self) -> Result<Value, Refusal> {
        if self.bound_kind != Some(OwnerKind::VscodePanel) && !self.is_browser_feedback_owner() {
            return Err("feedback_owner_unverified");
        }
        let tracker =
            crate::feedback::form::Tracker::release().ok_or("feedback_tracker_unconfigured")?;
        let kinds = crate::feedback::form::Kind::ALL
            .into_iter()
            .map(|kind| WorkbenchFeedbackKindForm {
                kind: kind.into(),
                title: kind.title().into(),
                fields: kind
                    .fields()
                    .iter()
                    .map(|(label, required)| WorkbenchFeedbackField {
                        label: (*label).into(),
                        required: *required,
                    })
                    .collect(),
            })
            .collect();
        outcome(WorkbenchOwnerOutcome::FeedbackForm {
            form: Box::new(WorkbenchFeedbackForm {
                destination: tracker.repository(),
                notice: crate::feedback::form::NOTICE.into(),
                kinds,
                title_limit: crate::feedback::form::TITLE_LIMIT as u64,
                field_limit: crate::feedback::form::FIELD_LIMIT as u64,
                body_limit: crate::feedback::form::BODY_LIMIT as u64,
            }),
        })
    }

    fn feedback_idle(&self) -> Result<(), Refusal> {
        if self.bound_kind != Some(OwnerKind::VscodePanel) {
            return Err("feedback_owner_unverified");
        }
        if self.feedback_delivery.is_some() {
            return Err("feedback_submission_in_progress");
        }
        Ok(())
    }

    fn start_feedback(
        &mut self,
        request_id: Incarnation,
        input: WorkbenchFeedbackSubmit,
    ) -> Result<(), Refusal> {
        self.feedback_idle()?;
        let Some(prepared) = self.feedback.as_ref() else {
            return Err("feedback_review_stale");
        };
        if prepared.review_id != input.review_id {
            return Err("feedback_review_stale");
        }
        if !prepared.review.redactions().is_empty() {
            return Err("feedback_secrets_detected");
        }
        if input
            .duplicate_risk_digest
            .as_deref()
            .is_some_and(|digest| !prepared.duplicate_warning || digest != prepared.review.digest())
        {
            return Err("feedback_review_stale");
        }
        let prepared = self.feedback.take().ok_or("feedback_review_stale")?;
        let submit = self.feedback_submit;
        let (finished, result) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("workbench-feedback-delivery".into())
            .spawn(move || {
                let submission = submit(&prepared.review, input.duplicate_risk_digest.as_deref());
                let _ = finished.send((prepared, submission));
            })
            .map_err(|_| "feedback_dispatch_unavailable")?;
        self.feedback_delivery = Some(FeedbackDelivery { request_id, result });
        Ok(())
    }

    fn poll_feedback(&mut self, now: Instant) {
        let Some(delivery) = &self.feedback_delivery else {
            return;
        };
        let (request_id, completed) = (delivery.request_id, delivery.result.try_recv());
        if matches!(completed, Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        self.feedback_delivery = None;
        self.lease = now + Duration::from_millis(OWNER_LEASE_MS);
        let result = match completed {
            Ok((mut prepared, submission))
                if submission.status == "feedback_duplicate_risk_unconfirmed" =>
            {
                // Delivery was refused before invoking gh. A live owner can
                // acquire fresh authority for this exact reviewed draft.
                if !self.closed {
                    prepared.duplicate_warning = true;
                    self.feedback = Some(prepared);
                }
                Err(submission.status)
            }
            Ok((_, submission)) if submission.status == "feedback_review_stale" => {
                Err(submission.status)
            }
            Ok((_, submission)) => Self::feedback_result(submission),
            Err(_) => Self::feedback_result(OwnerSubmission {
                status: "feedback_outcome_unknown",
                message: "The outcome is unknown. Check the tracker for the issue before trying again.",
                issue_url: None,
            }),
        };
        self.outcomes
            .push(reply(request_id, result.unwrap_or_else(refusal)));
    }

    fn feedback_result(submission: OwnerSubmission) -> Result<Value, Refusal> {
        outcome(WorkbenchOwnerOutcome::FeedbackSubmitted {
            result: Box::new(WorkbenchFeedbackResult {
                status: submission.status.into(),
                message: submission.message.into(),
                issue_url: submission.issue_url,
            }),
        })
    }

    fn preview(&mut self, input: WorkbenchPrepareTurn) -> Result<Value, Refusal> {
        let owner = self.selection_owner()?;
        self.previews.remove(input.conversation_id);
        if matches!(
            self.recording,
            Err(RecordingRefusal::RecordingPeerProofUnavailable)
        ) {
            return Err("recording_peer_proof_unavailable");
        }
        if help_chat::selected(input.draft.skill.as_ref()) {
            help_chat::require(
                &input.adapter_id,
                &input.history,
                input.turn_kind,
                input.edit_mode,
                input.draft.context_enabled
                    || !input.draft.evidence.is_empty()
                    || !input.draft.history.is_empty(),
            )?;
            if !help_chat::has_api_key(std::env::var("ANTHROPIC_API_KEY").ok().as_deref()) {
                return Err(help_chat::AUTH_UNAVAILABLE);
            }
        }
        check_route(
            &input.adapter_id,
            &input.history,
            input.turn_kind,
            input.edit_mode,
        )?;
        let mut binding = (self.preview_adapter.binding)(&input)?;
        binding.permission_revision = self.permission_context().permission_for_launch(
            &input.adapter_id,
            input.edit_mode,
            input.permission_revision.as_deref(),
            false,
        )?;
        let preview_binding = input.preview_binding.clone();
        let transport = (self.permission_root().ok(), self.permission_instance);
        let (result, evidence_warnings, screen_context_scoring) =
            self.previews.prepare(input, &binding, owner, transport)?;
        outcome(WorkbenchOwnerOutcome::TurnPrepared {
            result: Box::new(result),
            binding: Box::new(binding),
            preview_binding,
            evidence_warnings,
            screen_context_scoring,
            billing: WorkbenchBilling::Unknown,
        })
    }

    fn admission_claim(
        &mut self,
        control: WorkbenchAdmissionControl,
        raw: &serde_json::value::RawValue,
        now: Instant,
    ) -> Result<Value, Refusal> {
        let owner = self.selection_owner()?;
        let deadline = self.deadline();
        match control {
            WorkbenchAdmissionControl::Transfer {
                claim,
                expires_at_ms,
            } => {
                if owner != SelectionOwnerKind::Window {
                    return Err("workbench_owner_unverified");
                }
                let recording_claim = self
                    .recorder()
                    .and_then(|_| recording::transfer(&claim, raw));
                self.claims
                    .hold(*claim, self.owner_id, expires_at_ms, deadline, now, owner)?;
                if let Some(claim) = recording_claim {
                    self.recording_claims.insert(
                        (claim.conversation_id.into(), claim.click_id.into()),
                        Ok(claim),
                    );
                }
                Ok(json!({"status":"workbench_admission_held"}))
            }
            WorkbenchAdmissionControl::Prepared {
                conversation_id,
                click_id,
                packet_id,
                current_scope,
                preview_binding,
                current_binding,
                send_anyway,
            } => {
                let current_binding = current_binding
                    .as_deref()
                    .filter(|binding| binding.scope == *current_scope);
                let claim = self.previews.claim(
                    self.owner_id,
                    (conversation_id, click_id),
                    packet_id,
                    preview_binding.as_deref(),
                    current_binding,
                    send_anyway,
                )?;
                let claim = match claim {
                    preview::Prepared::Held(claim) => *claim,
                    preview::Prepared::Warn(sources) => {
                        return outcome(WorkbenchOwnerOutcome::SnapshotWarning { sources });
                    }
                };
                let recording_claim = self.recorder().and_then(|_| recording::prepared(&claim));
                self.claims.hold(
                    claim,
                    self.owner_id,
                    native_claim_clock_ms().saturating_add(MAX_CLAIM_TTL_MS),
                    deadline,
                    now,
                    owner,
                )?;
                self.previews.remove(conversation_id);
                if let (Some(recorder), Some(claim)) = (self.recorder(), recording_claim) {
                    let staged = recorder.stage(claim).map(|()| claim);
                    self.recording_claims
                        .insert((conversation_id, click_id), staged);
                }
                Ok(json!({"status":"workbench_admission_held"}))
            }
            WorkbenchAdmissionControl::ScopeChanged {
                owner_generation,
                conversation_id,
            } => {
                if owner_generation != self.owner_id {
                    return Err("workbench_owner_unverified");
                }
                self.claims.scope_changed(conversation_id);
                if let Some(pending) = self.pending_sends.remove(&conversation_id) {
                    pending.respond(&refusal(BINDING_MISMATCH), &mut self.outcomes);
                }
                self.recording_claims
                    .retain(|(conversation, _), _| *conversation != conversation_id);
                self.previews.remove(conversation_id);
                for (key, turn) in &mut self.turns {
                    if key.0 == conversation_id && (turn.children.is_some() || turn.help.is_some())
                    {
                        turn.stop(now, true, &mut self.outcomes);
                    }
                }
                Ok(json!({"status":"workbench_admission_revoked"}))
            }
        }
    }

    fn request_send(&mut self, id: Incarnation, input: SendTurn, now: Instant) -> Option<Value> {
        let key = (input.conversation_id, input.click_id);
        if self.turns.contains_key(&key) {
            return Some(self.send(input, now).unwrap_or_else(refusal));
        }
        let queued_replies: usize = self
            .pending_sends
            .values()
            .map(|send| send.requests.len())
            .sum();
        if let Some(pending) = self.pending_sends.get_mut(&input.conversation_id) {
            if input.click_id != pending.input.click_id {
                return Some(refusal("workbench_active_turn_conflict"));
            }
            if !pending.input.same_binding(&input) {
                return Some(refusal("workbench_click_conflict"));
            }
            if !pending.requests.contains(&id) {
                if queued_replies >= MAX_QUEUED_SEND_REPLIES {
                    return Some(refusal("workbench_owner_busy"));
                }
                pending.requests.push(id);
            }
            return None;
        }
        if let Some((&prior, turn)) = self
            .turns
            .iter()
            .find(|(key, turn)| key.0 == input.conversation_id && turn.read_only_copilot_cleanup())
            && let Some(deadline) = turn.drain_deadline
        {
            // Preserve the click and its original claim. The recorder serializes
            // conversation registrations, so submit only after close is queued.
            if queued_replies >= MAX_QUEUED_SEND_REPLIES {
                return Some(refusal("workbench_owner_busy"));
            }
            self.pending_sends.insert(
                input.conversation_id,
                PendingSend {
                    requests: vec![id],
                    input,
                    prior,
                    deadline: deadline + DRAIN_LIMIT,
                },
            );
            return None;
        }
        Some(self.send(input, now).unwrap_or_else(refusal))
    }

    fn poll_pending_sends(&mut self, now: Instant) {
        let ready: Vec<_> = self
            .pending_sends
            .iter()
            .filter_map(|(&conversation, pending)| {
                let blocked = self
                    .turns
                    .get(&pending.prior)
                    .is_some_and(|turn| turn.active() || matches!(turn.recorded, Ok(Some(_))));
                (!blocked || now >= pending.deadline).then_some((conversation, blocked))
            })
            .collect();
        for (conversation, blocked) in ready {
            let PendingSend {
                input, requests, ..
            } = self
                .pending_sends
                .remove(&conversation)
                .expect("queued Send");
            let outcome = if blocked {
                refusal("workbench_active_turn_conflict")
            } else {
                self.send(input, now).unwrap_or_else(refusal)
            };
            for request in requests {
                self.outcomes.push(reply(request, outcome.clone()));
            }
        }
    }

    fn send(&mut self, input: SendTurn, now: Instant) -> Result<Value, Refusal> {
        let key = (input.conversation_id, input.click_id);
        if let Some(prior) = self.turns.get(&key) {
            return if prior.input.same_binding(&input) {
                prior.startup_refusal.map_or_else(|| Ok(prior.reply()), Err)
            } else {
                Err("workbench_click_conflict")
            };
        }
        if self
            .turns
            .iter()
            .any(|(key, turn)| key.0 == input.conversation_id && turn.active())
        {
            return Err("workbench_active_turn_conflict");
        }
        if self.turns.len() >= MAX_TURNS {
            return Err("workbench_admission_capacity");
        }
        let raw = input.packet.get();
        let submitted: Option<TurnRequest> = (raw.len() <= MAX_TURN_REQUEST_JSON_BYTES)
            .then(|| serde_json::from_str(raw).ok())
            .flatten();
        if let Some(packet) = submitted
            .as_ref()
            .filter(|packet| help_chat::selected(packet.skill()))
        {
            help_chat::require(
                &input.adapter_id,
                &input.history,
                input.turn_kind,
                input.edit_mode,
                packet.context_enabled()
                    || !packet.attachment_bytes().is_empty()
                    || !packet.history().is_empty(),
            )?;
        }
        check_route(
            &input.adapter_id,
            &input.history,
            input.turn_kind,
            input.edit_mode,
        )?;
        if input.allow_subagents && input.adapter_id == "claude" {
            // Known issue for 1.9: safe mode drops the stdio coordinator server.
            return Err(claude::CHILDREN_UNAVAILABLE);
        }
        if input.allow_subagents && matches!(input.adapter_id.as_str(), "grok" | "agy") {
            return Err("workbench_subagents_off");
        }
        let recording_claim = self.recording_claims.remove(&key);
        if input.allow_subagents
            && matches!(
                self.recording,
                Err(RecordingRefusal::RecordingPeerProofUnavailable)
            )
        {
            return Err("workbench_children_peer_proof_unavailable");
        }
        if input.allow_subagents
            && (self.bound_kind == Some(OwnerKind::BrowserPage)
                || input.turn_kind == TurnKind::ReadOnly
                || recording_claim.is_none()
                || self.recorder().is_none())
        {
            return Err("workbench_subagents_off");
        }
        let prepared = self.prepare(&input, submitted, now)?;
        let help = if help_chat::selected(prepared.confirmed.skill()) {
            let root = self
                .help_root
                .clone()
                .or_else(help_chat::installed_runtime)
                .ok_or(help_chat::UNAVAILABLE)?;
            Some(help_chat::Session::new(root))
        } else {
            None
        };
        let children = input
            .allow_subagents
            .then(|| {
                children::Supervisor::bind(
                    &prepared,
                    self.preview_adapter.launch,
                    self.permission_context(),
                )
                .map(Box::new)
            })
            .transpose()?;
        let mut turn = Turn::admit(self.owner_id, input, prepared, now)?;
        turn.children = children;
        turn.help = help;
        turn.recorded = match &self.recording {
            Ok(recorder) => match recording_claim.transpose() {
                Ok(claim) => recorder
                    .as_ref()
                    .zip(claim)
                    .map(|(recorder, claim)| {
                        recorder.register(claim, &turn.snapshot.receipt, &turn.cwd)
                    })
                    .transpose(),
                Err(code) => Err(code),
            },
            Err(refusal) => Err(*refusal),
        };
        turn.registered_recording = matches!(turn.recorded, Ok(Some(_)));
        if turn
            .prepared
            .as_ref()
            .is_some_and(|launch| launch.require_account)
        {
            let route = self
                .recorder()
                .zip(turn.recorded.as_ref().ok().and_then(Option::as_ref))
                .and_then(|(recorder, recorded)| {
                    recorder.evidence(recorded, &turn.snapshot.receipt)
                });
            if let Some(route) = route.filter(|route| route.prepare()) {
                if let Some(help) = &mut turn.help {
                    help.configure_evidence(route.clone());
                }
                turn.evidence = Some(route);
            } else {
                if let Some((recorder, recorded)) = self
                    .recorder()
                    .zip(turn.recorded.as_ref().ok().and_then(Option::as_ref))
                {
                    recorder.close(recorded);
                }
                return Err(
                    if matches!(
                        self.recording,
                        Err(RecordingRefusal::RecordingPeerProofUnavailable)
                    ) {
                        "recording_peer_proof_unavailable"
                    } else {
                        evidence_mcp::UNAVAILABLE
                    },
                );
            }
        }
        if turn.snapshot.receipt.allow_subagents {
            let policy = turn
                .recorded
                .as_ref()
                .map(|recorded| {
                    recorded
                        .as_ref()
                        .and_then(|turn| turn.child_policy.as_ref())
                })
                .map_err(|code| *code);
            turn.snapshot.receipt.child_limit = recording::child_limit(policy)?;
        }
        turn.changed();
        let initial = turn.reply();
        self.turns.insert(key, turn);
        Ok(initial)
    }

    fn prepare(
        &mut self,
        input: &SendTurn,
        submitted: Option<TurnRequest>,
        now: Instant,
    ) -> Result<Prepared, Refusal> {
        let mismatch = BINDING_MISMATCH;
        let key = (input.conversation_id, input.click_id);
        let claim = self.claims.take(key, now);
        let submitted = submitted.ok_or(mismatch)?;
        if claim.is_none() && self.claims.take_expired(key) {
            return Err(airk_core::workbench_admission::SEND_CLAIM_EXPIRED);
        }
        let help = help_chat::selected(submitted.skill());
        let mut native = if let Some(claim) = claim {
            let binding = claim.binding;
            if submitted != claim.packet
                || input.adapter_id != binding.adapter_id
                || input.history != binding.history
                || input.turn_kind != binding.turn_kind
                || input.edit_mode != binding.effective_edit_mode
            {
                return Err(mismatch);
            }
            self.permission_context().permission_for_launch(
                &input.adapter_id,
                input.edit_mode,
                binding.permission_revision.as_deref(),
                true,
            )?;
            let conversation =
                ConversationScope::capture(claim.captured_scope, binding.working_directory.clone())
                    .map_err(|_| mismatch)?;
            Prepared {
                launch: (self.preview_adapter.launch)(&binding)?,
                confirmed: claim.packet,
                conversation,
                current_scope: claim.current_scope,
                origins: claim.qualified_origins,
                adapter_version: binding.adapter_version,
                destination: binding.destination,
            }
        } else {
            let prepared = (self.admission)(key)?;
            self.permission_context().permission_for_launch(
                &input.adapter_id,
                input.edit_mode,
                None,
                true,
            )?;
            prepared
        };
        if submitted != native.confirmed
            || submitted.read_scope_id() != native.conversation.read_scope_id()
        {
            return Err(mismatch);
        }
        native
            .conversation
            .require_read_scope(&native.current_scope)
            .map_err(|_| mismatch)?;
        submitted
            .validate_with_origins(|origin| native.origins.contains(origin))
            .map_err(|_| mismatch)?;
        if submitted.destination() != native.destination {
            return Err("workbench_route_unavailable");
        }
        let folder = Path::new(native.conversation.intended_write_folder());
        if folder.canonicalize().ok().as_ref() != Some(&native.launch.cwd)
            || !native.launch.cwd.is_dir()
        {
            return Err(mismatch);
        }
        if help
            && !help_chat::has_api_key(
                native
                    .launch
                    .environment
                    .get("ANTHROPIC_API_KEY")
                    .map(String::as_str),
            )
        {
            return Err(help_chat::AUTH_UNAVAILABLE);
        }
        native.launch.content = claude::turn_content(&submitted);
        Ok(native)
    }
}

enum PermissionReply {
    Claude(Value),
    Acp(acp::Permission),
    Codex(codex::Permission),
}

struct Approval {
    id: Incarnation,
    vendor_id: String,
    path: Option<String>,
    can_allow: bool,
    reply: PermissionReply,
}

struct PendingAnswer {
    permission: Incarnation,
    vendor_id: String,
    request_id: Incarnation,
    choice: &'static str,
}

struct Turn {
    input: SendTurn,
    snapshot: TurnSnapshot,
    prepared: Option<Launch>,
    help: Option<help_chat::Session>,
    evidence: Option<recording::EvidenceRelay>,
    /// Claude's init reported the in-process turn server connected.
    evidence_verified: bool,
    recorded: Result<Option<RecordedTurn>, RecordingRefusal>,
    registered_recording: bool,
    link: Option<Link>,
    children: Option<Box<children::Supervisor>>,
    child_job: Option<(
        std::sync::Arc<super::native::ChildJob>,
        std::sync::Arc<super::native::ChildJob>,
    )>,
    prompt_id: Incarnation,
    waiting_for_replay: bool,
    acp: Option<acp::Session>,
    codex: Option<codex::Session>,
    codex_stdout_closed: bool,
    stdout_closed: Option<Instant>,
    acp_exit_deadline: Option<Instant>,
    diagnostic: Option<agent_feedback::Diagnostic>,
    startup_refusal: Option<Refusal>,
    interrupt_deadline: Option<Instant>,
    cwd: PathBuf,
    approval: Option<Approval>,
    answer: Option<PendingAnswer>,
    fenced: bool,
    acknowledged: bool,
    ack_deadline: Instant,
    drain_deadline: Option<Instant>,
    awaiting_clean_exit: bool,
    drain_termination: Option<airk_core::agent_assist::receipt::Termination>,
    events: VecDeque<(usize, Value)>,
    event_bytes: usize,
    sequence: u32,
}

impl Turn {
    fn admit(
        owner: Incarnation,
        input: SendTurn,
        prepared: Prepared,
        now: Instant,
    ) -> Result<Self, Refusal> {
        let process_owner_id = new_id()?;
        let receipt = Receipt {
            owner_id: owner,
            conversation_id: input.conversation_id,
            click_id: input.click_id,
            process_owner_id,
            adapter_id: input.adapter_id.clone(),
            packet_id: prepared.confirmed.packet_id(),
            packet_sha256: prepared.confirmed.packet_sha256(),
            intended_write_folder: (input.turn_kind == TurnKind::Work)
                .then(|| prepared.launch.cwd.display().to_string()),
            read_scope_id: prepared.conversation.read_scope_id(),
            executable: prepared.launch.executable.display().to_string(),
            adapter_version: prepared.adapter_version,
            destination: prepared.destination,
            effective_edit_mode: input.edit_mode,
            history: input.history.clone(),
            turn_kind: input.turn_kind,
            allow_subagents: input.allow_subagents,
            child_limit: 0,
        };
        let codex = prepared.launch.codex.then(codex::Session::new);
        let startup_limit = if let Some(client) = prepared.launch.acp {
            client.startup_limit()
        } else if codex.is_some() {
            codex::STARTUP_LIMIT
        } else {
            ACK_LIMIT
        };
        let turn = Self {
            prompt_id: input.click_id,
            waiting_for_replay: false,
            input,
            snapshot: TurnSnapshot {
                agent_failure: None,
                receipt,
                phase: Phase::Admitted,
                vendor_session_id: None,
                vendor_turn_id: None,
                terminal_kind: None,
                uncertain_reason: None,
                stop_status: StopStatus::NotStarted,
            },
            cwd: prepared.launch.cwd.clone(),
            acp: prepared
                .launch
                .acp
                .map(|client| acp::Session::for_launch(client, prepared.launch.require_account)),
            codex,
            codex_stdout_closed: false,
            stdout_closed: None,
            acp_exit_deadline: None,
            diagnostic: None,
            startup_refusal: None,
            interrupt_deadline: None,
            prepared: Some(prepared.launch),
            help: None,
            evidence: None,
            evidence_verified: false,
            recorded: Ok(None),
            registered_recording: false,
            link: None,
            children: None,
            child_job: None,
            approval: None,
            answer: None,
            fenced: false,
            acknowledged: false,
            ack_deadline: now + startup_limit,
            drain_deadline: None,
            awaiting_clean_exit: false,
            drain_termination: None,
            events: VecDeque::new(),
            event_bytes: 0,
            sequence: 0,
        };
        Ok(turn)
    }

    fn active(&self) -> bool {
        self.prepared.is_some()
            || self.link.is_some()
            || self.drain_deadline.is_some()
            || self
                .children
                .as_ref()
                .is_some_and(|children| !children.drained())
    }

    fn read_only_copilot_cleanup(&self) -> bool {
        self.awaiting_clean_exit
            && self.input.adapter_id == "copilot"
            && self.input.turn_kind == TurnKind::ReadOnly
            && self.snapshot.stop_status == StopStatus::Stopping
    }

    fn reply(&self) -> Value {
        json!({"status":"turn","turn":self.snapshot})
    }

    fn cursor(&self) -> Cursor {
        let receipt = &self.snapshot.receipt;
        Cursor {
            owner_id: receipt.owner_id,
            conversation_id: receipt.conversation_id,
            click_id: receipt.click_id,
            sequence: self.sequence,
        }
    }

    fn read(&self, cursor: Option<Cursor>) -> Result<Value, Refusal> {
        let is_status_read = cursor.is_none();
        let after = if let Some(cursor) = cursor {
            let current = self.cursor();
            if cursor.owner_id != current.owner_id
                || cursor.conversation_id != current.conversation_id
                || cursor.click_id != current.click_id
                || cursor.sequence == 0
                || cursor.sequence > current.sequence
            {
                return Err("workbench_cursor_scope_mismatch");
            }
            cursor.sequence
        } else {
            0
        };
        if is_status_read
            && self.snapshot.agent_failure.is_none()
            && let Some(code) = self.startup_refusal
        {
            return Err(code);
        }
        let gap = self.sequence > after
            && self.events.front().is_none_or(|(_, first)| {
                first["cursor"]["sequence"].as_u64().unwrap_or(0) > u64::from(after) + 1
            });
        let events: Vec<_> = self
            .events
            .iter()
            .map(|(_, e)| e)
            .filter(|e| e["cursor"]["sequence"].as_u64().unwrap_or(0) > u64::from(after))
            .collect();
        let next_cursor = events.last().map(|e| &e["cursor"]);
        Ok(json!({
            "status":"turn_read","turn":self.snapshot,
            "events":events,"next_cursor":next_cursor,"gap":gap,
        }))
    }

    fn event(&mut self, mut event: Value) {
        let Some(sequence) = self.sequence.checked_add(1) else {
            // Do not wrap or publish a cursor that could bind an older event.
            return;
        };
        self.sequence = sequence;
        if let Ok(Some(recorded)) = &mut self.recorded
            && let Some(decision) = recording::permission_decision(&event)
        {
            recorded.decision(decision);
        }
        event["cursor"] = json!(self.cursor());
        let size = event.to_string().len();
        while self.events.len() >= MAX_BUFFERED_EVENTS
            || self.event_bytes + size > MAX_BUFFERED_EVENT_BYTES
        {
            let Some((removed, _)) = self.events.pop_front() else {
                return;
            };
            self.event_bytes -= removed;
        }
        self.events.push_back((size, event));
        self.event_bytes += size;
    }

    fn client_output(&mut self, text: &str) {
        if let Ok(Some(recorded)) = &mut self.recorded {
            recorded.client_output(text);
        }
        self.event(json!({"kind":"output","text":text}));
    }

    fn changed(&mut self) {
        self.event(json!({"kind":"turn","turn":self.snapshot}));
    }

    fn init_id(&self) -> String {
        format!("airk-init-{}", self.input.click_id)
    }

    fn claude_interrupt_id(&self) -> String {
        format!("airk-interrupt-{}", self.prompt_id)
    }

    fn observe_recording(&mut self, recorder: Option<&Recorder>) {
        let recording_live = self.active_recording();
        if let Some(recorder) = recorder
            && let Ok(Some(recorded)) = &mut self.recorded
        {
            let flushed = recorded.flush_activity(recorder, !recording_live);
            if !recording_live {
                if flushed && recorder.close(recorded) {
                    self.recorded = Ok(None);
                    if self.snapshot.stop_status != StopStatus::Stopped {
                        self.snapshot.stop_status = StopStatus::Stopped;
                        self.changed();
                    }
                }
            } else {
                recorder.observe(
                    recorded,
                    self.link.as_ref(),
                    self.snapshot.vendor_session_id.as_deref(),
                    self.snapshot.vendor_turn_id.as_deref(),
                );
            }
        }
    }

    fn active_recording(&self) -> bool {
        self.link.is_some()
            || self.prepared.is_some()
            || self.drain_deadline.is_some()
            || self.snapshot.phase == Phase::Admitted
    }

    fn tick_tree(&mut self, now: Instant, outcomes: &mut Vec<Value>, recorder: Option<&Recorder>) {
        // On shutdown, terminate the whole job before polling child leaves.
        let stopping = self.drain_deadline.is_some();
        if stopping {
            self.poll_drain(now, Link::drain);
        }
        if let Some(mut children) = self.children.take() {
            children.tick(self, now, outcomes, recorder);
            let complete =
                children.completing() && !children.busy() && self.drain_deadline.is_none();
            self.children = Some(children);
            if complete {
                self.complete(false, now, outcomes);
            }
        }
        if !stopping {
            self.tick(now, outcomes);
        }
    }

    fn spawn_link(&self, launch: &Launch) -> anyhow::Result<Link> {
        let mode = self.input.edit_mode;
        let history = &self.input.history;
        if self.help.is_some() {
            Link::spawn_help(launch, help_chat::arguments())
        } else if let Some(children) = &self.children {
            children.spawn_coordinator(launch, mode, history, self.evidence.clone())
        } else {
            let containment = self
                .child_job
                .as_ref()
                .map(|(outer, leaf)| (outer.as_ref(), leaf.clone()));
            Link::spawn_in(
                launch,
                mode,
                history,
                containment,
                None,
                self.evidence.clone(),
            )
        }
    }

    fn acp_startup_expired(&self, now: Instant) -> bool {
        self.acp.is_some()
            && self.snapshot.phase == Phase::Admitted
            && !self.fenced
            && self.drain_deadline.is_none()
            && now >= self.ack_deadline
    }

    fn tick(&mut self, now: Instant, outcomes: &mut Vec<Value>) {
        // Enforce the admission deadline before consuming a queued startup reply.
        if self.acp_startup_expired(now) {
            #[cfg(all(windows, debug_assertions, feature = "test-support"))]
            super::claude::observe_i4_acp(super::claude::I4AcpObservation::StartupTimedOut);
            if self.input.adapter_id == "agy" {
                self.refuse_startup(super::antigravity::STARTUP_TIMEOUT, now, outcomes);
            } else {
                self.publish_failure_with(agent_feedback::startup_timeout);
                self.lost(now, outcomes);
            }
            self.poll_drain(now, Link::drain);
            return;
        }
        if let Some(launch) = self.prepared.as_ref()
            && self.link.is_none()
        {
            match self.spawn_link(launch) {
                Ok(link) => {
                    if let Ok(Some(recorded)) = &mut self.recorded {
                        recorded.process_launched();
                    }
                    let initialize = if let Some(acp) = &mut self.acp {
                        acp.configure_evidence(link.acp_evidence().cloned());
                        acp::initialize()
                    } else if self.codex.is_some() {
                        codex::initialize()
                    } else {
                        claude::initialize(&self.init_id())
                    };
                    let initialized = link.enqueue(initialize, None);
                    self.link = Some(link);
                    self.snapshot.stop_status = StopStatus::Running;
                    self.changed();
                    if !initialized {
                        if self.help.is_some() {
                            self.refuse_startup(help_chat::UNAVAILABLE, now, outcomes);
                        } else {
                            self.lost(now, outcomes);
                        }
                    }
                }
                Err(_) if self.help.is_some() => {
                    self.refuse_startup(help_chat::UNAVAILABLE, now, outcomes)
                }
                Err(_) if self.acp.is_some() => {
                    self.refuse_startup(acp::STARTUP_UNAVAILABLE, now, outcomes)
                }
                Err(_) => self.lost(now, outcomes),
            }
        }
        if self.drain_deadline.is_none() {
            if let Some(help) = self.help.as_mut() {
                match help.take_reply() {
                    Ok(Some(frame)) => self.send_vendor(frame, now, outcomes),
                    Ok(None) => {}
                    Err(code) => self.refuse_startup(code, now, outcomes),
                }
            }
            let evidence_replies = self
                .link
                .as_ref()
                .map(Link::take_evidence_replies)
                .unwrap_or_default();
            for frame in evidence_replies {
                if self.drain_deadline.is_some() {
                    break;
                }
                self.send_vendor(frame, now, outcomes);
            }
            let events = self
                .link
                .as_ref()
                .map(Link::take_events)
                .unwrap_or_default();
            for event in events {
                match event {
                    Event::Frame(frame) if self.accepts_vendor_frames() => {
                        if self.acp.is_some() {
                            self.vendor_acp(&frame, now, outcomes);
                        } else if self.codex.is_some() {
                            self.vendor_codex(&frame, now, outcomes);
                        } else {
                            self.vendor(frame, now, outcomes);
                        }
                    }
                    Event::Frame(_) => {}
                    Event::Written { response_id } => {
                        if self
                            .answer
                            .as_ref()
                            .is_some_and(|pending| pending.vendor_id == response_id)
                        {
                            let pending = self.answer.take().expect("matched pending answer");
                            self.snapshot.phase = Phase::Streaming;
                            self.changed();
                            self.event(json!({"kind":"permission_resolved","permission_id":pending.permission,"resolution":"answered","choice_id":pending.choice}));
                            outcomes.push(reply(pending.request_id, json!({
                                "status":"permission_relayed","permission_id":pending.permission,
                            })));
                        }
                    }
                    Event::StdoutClosed if self.help.is_some() && !self.fenced => {
                        self.refuse_startup(help_chat::UNAVAILABLE, now, outcomes);
                    }
                    Event::Diagnostic(diagnostic) => self.remember_diagnostic(diagnostic),
                    Event::StdoutClosed if self.codex_starting() => self.codex_stdout_closed = true,
                    Event::StdoutClosed => self.stdout_closed = Some(now + DIAGNOSTIC_DRAIN_LIMIT),
                    Event::WriterClosed if self.stdout_closed.is_some() => {}
                    Event::WriterClosed => self.lost(now, outcomes),
                }
                if self.drain_deadline.is_some() {
                    break;
                }
            }
            if self.drain_deadline.is_none()
                && !self.acknowledged
                && self
                    .children
                    .as_ref()
                    .is_some_and(|children| children.busy())
            {
                // The attested coordinator can start a child before its
                // vendor emits any text. Preserve the separate vendor ACK.
                self.ack_deadline = now + ACK_LIMIT;
            }

            if self.drain_deadline.is_none()
                && self.acp.is_some()
                && self.acp_exit_deadline.is_none()
                && self.link.as_mut().and_then(Link::observed_exit).is_some()
            {
                // A descendant can retain the leader's pipes after it exits.
                // Leave a bounded window for the stdout reader and diagnostics.
                self.acp_exit_deadline = Some(now + DIAGNOSTIC_DRAIN_LIMIT);
            }
            if self.drain_deadline.is_none()
                && self.codex_starting()
                && (now >= self.ack_deadline
                    || (self.codex_stdout_closed
                        && self.link.as_ref().is_some_and(Link::diagnostics_closed)))
            {
                let code = if self.link.as_ref().is_some_and(Link::import_wait) {
                    codex::IMPORT_TIMEOUT
                } else {
                    "workbench_codex_startup_unavailable"
                };
                self.refuse_startup(code, now, outcomes);
            } else if self.drain_deadline.is_none()
                && (self.stdout_closed.is_some_and(|deadline| {
                    now >= deadline || self.link.as_ref().is_none_or(Link::diagnostics_closed)
                }) || self
                    .acp_exit_deadline
                    .is_some_and(|deadline| now >= deadline))
            {
                if self.help.is_some() && !self.fenced {
                    self.refuse_startup(help_chat::UNAVAILABLE, now, outcomes);
                } else {
                    if self.acp.is_some() && self.fenced {
                        self.publish_failure_with(agent_feedback::connection_closed);
                    }
                    self.lost(now, outcomes);
                }
            } else if self.drain_deadline.is_none()
                && self.help.is_some()
                && !self.fenced
                && now >= self.ack_deadline
            {
                self.refuse_startup(help_chat::UNAVAILABLE, now, outcomes);
            } else if self.drain_deadline.is_none() {
                if self
                    .interrupt_deadline
                    .is_some_and(|deadline| now >= deadline)
                {
                    self.lost(now, outcomes);
                } else if self.acp.is_none()
                    && !self.acknowledged
                    && now >= self.ack_deadline
                    && self.link.is_some()
                {
                    if self.fenced {
                        self.publish_failure_with(agent_feedback::acknowledgement_timeout);
                    }
                    self.lost(now, outcomes);
                }
            }
        }
        self.poll_drain(now, Link::drain);
    }

    fn poll_drain(&mut self, now: Instant, confirm: impl FnOnce(&mut Link) -> bool) {
        if let Some(deadline) = self.drain_deadline {
            if self.awaiting_clean_exit
                && now < deadline
                && let Some(link) = &mut self.link
            {
                // Discard shutdown output after the final result so a full
                // pipe cannot block the child from exiting.
                drop(link.take_events());
                if link.observed_exit().is_none() {
                    return;
                }
            }
            // Remember the native status before terminating the job. Windows' forced
            // termination supplies its own exit code; it is not a vendor result.
            if self.drain_termination.is_none()
                && let Some(link) = &mut self.link
            {
                use airk_core::agent_assist::receipt::Termination;
                self.drain_termination = Some(
                    if matches!(self.snapshot.terminal_kind, Some(Terminal::Cancelled))
                        || matches!(
                            self.snapshot.uncertain_reason,
                            Some(Uncertain::OwnerLostAfterFence)
                        )
                    {
                        Termination::Cancellation
                    } else {
                        link.observed_exit().unwrap_or(Termination::Unknown)
                    },
                );
            }
            // A stdio setup failure can happen after the process joined its job.
            // Keep the independent containment witness until drain is proven.
            let outer_drained = self
                .children
                .as_ref()
                .is_none_or(|children| children.drain_outer());
            let retained_leaf_drained = self.link.is_some()
                || self.child_job.as_ref().is_none_or(|(_, leaf)| {
                    leaf.terminate_and_wait(Duration::from_millis(10)).is_ok()
                });
            let coordinator_drained = match &mut self.link {
                Some(link) => confirm(link),
                None => self
                    .children
                    .as_ref()
                    .is_none_or(|children| children.drain_coordinator()),
            };
            if outer_drained && retained_leaf_drained && coordinator_drained {
                if let Ok(Some(recorded)) = &mut self.recorded {
                    if let Some(termination) = self.drain_termination {
                        recorded.process_exited(termination);
                    }
                    // Outer job, retained leaf and coordinator have drained.
                    recorded.tree_drained();
                }
                self.link = None;
                self.child_job = None;
                self.drain_deadline = None;
                // Publish Stopped after the recorder acknowledges the final
                // observations. Live readers use that state for their last read.
                if !matches!(self.recorded, Ok(Some(_))) {
                    self.snapshot.stop_status = StopStatus::Stopped;
                    self.changed();
                }
            } else if now >= deadline && self.snapshot.stop_status != StopStatus::StopUnconfirmed {
                self.snapshot.stop_status = StopStatus::StopUnconfirmed;
                self.changed();
            }
        }
    }

    fn vendor(&mut self, frame: Value, now: Instant, outcomes: &mut Vec<Value>) {
        if self.snapshot.phase == Phase::Terminal {
            return;
        }
        if let Some(session) = frame.get("session_id").filter(|value| !value.is_null()) {
            let Some(session) = session.as_str().filter(|value| valid_id(value)) else {
                self.lost(now, outcomes);
                return;
            };
            if self
                .snapshot
                .vendor_session_id
                .as_deref()
                .is_some_and(|old| old != session)
            {
                self.lost(now, outcomes);
                return;
            }
            if self.snapshot.vendor_session_id.is_none() {
                if let History::Resume { vendor_session_id } = &self.input.history
                    && vendor_session_id != session
                {
                    self.lost(now, outcomes);
                    return;
                }
                self.snapshot.vendor_session_id = Some(session.into());
            }
        }

        let calls_open = self.fenced
            && self.evidence_verified
            && self.snapshot.vendor_session_id.is_some()
            && self.interrupt_deadline.is_none()
            && self.drain_deadline.is_none();
        if self
            .link
            .as_ref()
            .is_some_and(|link| link.serve_evidence(&frame, calls_open))
        {
            return;
        }
        if self.help.is_some() && self.handle_help(&frame, now, outcomes) {
            return;
        }
        let expected_mode = self.help.as_ref().map_or_else(
            || claude::reported_permission_mode(self.input.edit_mode),
            |_| help_chat::MODE,
        );
        let session_verified =
            self.input.history == History::Fresh || self.snapshot.vendor_session_id.is_some();
        match frame["type"].as_str() {
            Some("control_response")
                if self.interrupt_deadline.is_some()
                    && frame["response"]["request_id"].as_str()
                        == Some(&self.claude_interrupt_id()) =>
            {
                if frame["response"]["subtype"] == "success"
                    && self
                        .interrupt_deadline
                        .is_some_and(|deadline| now < deadline)
                {
                    self.snapshot.phase = Phase::Terminal;
                    self.snapshot.terminal_kind = Some(Terminal::Cancelled);
                    self.begin_drain(now, outcomes, false);
                } else {
                    self.lost(now, outcomes);
                }
            }
            Some("control_response")
                if frame["response"]["request_id"].as_str() == Some(&self.init_id()) =>
            {
                let response = &frame["response"];
                if response["subtype"] != "success"
                    || response["response"]["current_permission_mode"].as_str()
                        != Some(expected_mode)
                {
                    let message = response["error"]
                        .as_str()
                        .unwrap_or("The agent did not confirm its requested permission mode.");
                    if let Some(issue) = agent_feedback::Diagnostic::read(
                        message,
                        response["error"]
                            .is_null()
                            .then_some(FailureReason::Configuration),
                    ) {
                        self.remember_diagnostic(issue);
                    }
                    self.lost(now, outcomes);
                    return;
                }
                if let Some(code) = self
                    .prepared
                    .as_ref()
                    .and_then(|launch| launch.account_refusal(&response["response"]["account"]))
                {
                    self.refuse_startup(code, now, outcomes);
                    return;
                }
                self.send_claude_prompt(now, outcomes);
            }
            Some("system") if frame["subtype"] == "init" && self.fenced => {
                if frame["permissionMode"].as_str() != Some(expected_mode) {
                    self.lost(now, outcomes);
                } else if self.link.as_ref().is_some_and(Link::serves_sdk_evidence) {
                    if evidence_mcp::claude_init_connected(&frame)
                        && self.snapshot.vendor_session_id.is_some()
                    {
                        self.evidence_verified = true;
                    } else {
                        // Decision 78: a turn never runs without its AIRK connection.
                        self.refuse_startup(evidence_mcp::UNAVAILABLE, now, outcomes);
                    }
                }
            }
            Some("user")
                if self.fenced
                    && frame["isReplay"] == true
                    && frame["uuid"].as_str() == Some(&self.prompt_id.to_string()) =>
            {
                self.waiting_for_replay = false;
                self.acknowledge();
            }
            Some("stream_event") if self.fenced && !self.waiting_for_replay => {
                if frame["event"]["type"] == "content_block_delta"
                    && frame["event"]["delta"]["type"] == "text_delta"
                    && let Some(text) = frame["event"]["delta"]["text"].as_str()
                {
                    self.acknowledge();
                    if self.snapshot.phase != Phase::WaitingForApproval {
                        self.snapshot.phase = Phase::Streaming;
                    }
                    self.client_output(text);
                }
            }
            Some("control_request")
                if self.fenced
                    && !self.waiting_for_replay
                    && self.interrupt_deadline.is_none()
                    && frame["request"]["subtype"] == "can_use_tool" =>
            {
                if session_verified {
                    self.permission(&frame, now, outcomes);
                } else {
                    self.lost(now, outcomes);
                }
            }
            Some("result") if self.fenced && !self.waiting_for_replay => {
                if !session_verified {
                    self.lost(now, outcomes);
                    return;
                }
                let Some(error) = frame["is_error"].as_bool() else {
                    self.lost(now, outcomes);
                    return;
                };
                self.acknowledge();
                if error
                    && let Some(issue) = frame["errors"]
                        .as_array()
                        .and_then(|errors| errors.iter().rev().find_map(Value::as_str))
                        .or_else(|| frame["result"].as_str())
                        .and_then(|message| agent_feedback::Diagnostic::read(message, None))
                {
                    self.remember_diagnostic(issue);
                }
                let interrupt_pending = self.interrupt_deadline.is_some();
                self.complete(error, now, outcomes);
                if interrupt_pending && self.snapshot.phase == Phase::Terminal {
                    self.event(json!({
                        "kind":"output",
                        "text":"Workbench kept Claude's result because it arrived before the interrupt reply.\n",
                    }));
                }
            }
            _ => {}
        }
    }

    fn send_claude_prompt(&mut self, now: Instant, outcomes: &mut Vec<Value>) {
        if let Some(launch) = self.prepared.take() {
            // The receipt is already in the actor ledger. Fence the attempt
            // before enqueueing any vendor prompt bytes.
            self.fenced = true;
            self.send_vendor(
                claude::user_message(&self.prompt_id.to_string(), launch.content),
                now,
                outcomes,
            );
        }
    }

    fn handle_help(&mut self, frame: &Value, now: Instant, outcomes: &mut Vec<Value>) -> bool {
        let init_id = self.init_id();
        let probe_id = format!("{init_id}-help");
        let help = self.help.as_mut().expect("Help turn");
        let response = &frame["response"];
        let verified = match frame["type"].as_str() {
            Some("control_response") if response["request_id"] == init_id => {
                if help.version.is_some()
                    || response["subtype"] != "success"
                    || response["response"]["current_permission_mode"] != help_chat::MODE
                    || !response["pending_permission_requests"]
                        .as_array()
                        .is_some_and(Vec::is_empty)
                {
                    Err(help_chat::UNAVAILABLE)
                } else if let Some(version) = help_chat::version(&response["response"]) {
                    help.version = Some(version);
                    Ok(None)
                } else {
                    Err(help_chat::UNAVAILABLE)
                }
            }
            Some("control_response") if response["request_id"] == probe_id => {
                if !self.fenced && help.probe_sent && help_chat::status_verified(response) {
                    self.ack_deadline = now + ACK_LIMIT;
                    self.send_claude_prompt(now, outcomes);
                    return true;
                }
                Err(help_chat::UNAVAILABLE)
            }
            Some("control_request") => help.handle(frame, self.fenced),
            Some("system") if frame["subtype"] == "init" => {
                if help_chat::init_verified(frame, help.version) {
                    help.runtime_verified = true;
                    Ok(None)
                } else {
                    Err(help_chat::UNAVAILABLE)
                }
            }
            Some("system") if frame["tag"] == "managed_mcp_arrived" => Err(help_chat::UNAVAILABLE),
            Some("result" | "stream_event") if !self.fenced || !help.runtime_verified => {
                Err(help_chat::UNAVAILABLE)
            }
            _ => return false,
        };
        match verified {
            Ok(reply) => {
                let probe = help.version.is_some() && help.listed && !help.probe_sent;
                help.probe_sent |= probe;
                if let Some(reply) = reply {
                    self.send_vendor(reply, now, outcomes);
                }
                if probe && self.drain_deadline.is_none() {
                    self.send_vendor(help_chat::probe(&probe_id), now, outcomes);
                }
            }
            Err(code) => self.refuse_startup(code, now, outcomes),
        }
        true
    }

    fn vendor_acp(&mut self, frame: &Value, now: Instant, outcomes: &mut Vec<Value>) {
        let update =
            self.acp
                .as_mut()
                .expect("ACP session")
                .update(frame, self.input.edit_mode, &self.cwd);
        match update {
            acp::Update::Ignore => {}
            acp::Update::Send(frame) => self.send_vendor(frame, now, outcomes),
            acp::Update::Ready(session) if !self.fenced => {
                let Some(launch) = self.prepared.take() else {
                    self.lost(now, outcomes);
                    return;
                };
                self.snapshot.vendor_session_id = Some(session.clone());
                #[cfg(all(windows, debug_assertions, feature = "test-support"))]
                if super::claude::i4_acp_discovery_only() {
                    super::claude::observe_i4_acp(super::claude::I4AcpObservation::PromptHeld);
                    self.changed();
                    return;
                }
                self.fenced = true;
                if let Some(frame) = self
                    .acp
                    .as_mut()
                    .and_then(|acp| acp.prompt(&session, launch.content))
                {
                    self.send_vendor(frame, now, outcomes);
                    if self.drain_deadline.is_none() {
                        self.changed();
                    }
                } else {
                    self.lost(now, outcomes);
                }
            }
            acp::Update::Text(text) if self.fenced => {
                self.acknowledge();
                if self.snapshot.phase != Phase::WaitingForApproval {
                    self.snapshot.phase = Phase::Streaming;
                }
                self.client_output(&text);
            }
            acp::Update::ToolProgress if self.fenced => {
                #[cfg(all(windows, debug_assertions, feature = "test-support"))]
                if !self.acknowledged {
                    super::claude::observe_i4_acp(
                        super::claude::I4AcpObservation::PromptToolProgress,
                    );
                }
                self.acknowledge();
            }
            acp::Update::ThoughtProgress if self.fenced => self.acknowledge(),
            acp::Update::Permission(permission) if self.fenced => {
                let vendor_id = permission.rpc_id.to_string();
                let path = permission.path.clone();
                let action = permission.title.clone().unwrap_or_else(|| {
                    if permission.edit {
                        "Edit"
                    } else {
                        "Other tool"
                    }
                    .into()
                });
                let allow = permission.label(true).is_some() && permission.edit;
                self.present_permission(
                    vendor_id,
                    path,
                    &action,
                    allow,
                    PermissionReply::Acp(permission),
                    now,
                    outcomes,
                );
            }
            acp::Update::SignInRequired(hint) if !self.fenced => {
                self.event(json!({"kind":"output","text":hint}));
                self.diagnostic = frame["error"]["message"].as_str().and_then(|text| {
                    agent_feedback::Diagnostic::read(text, Some(FailureReason::SignIn))
                });
                self.refuse_startup(super::auth::NOT_SIGNED_IN, now, outcomes);
            }
            acp::Update::CopilotRefused(refusal) if !self.fenced => {
                let failure = refusal.feedback(frame, &self.cwd);
                let recovery = failure.recovery_lines().join("\n");
                self.record_failure(failure);
                self.refuse_startup_with_message(refusal.code(), &recovery, now, outcomes);
            }
            acp::Update::Lost if !self.fenced => {
                self.refuse_startup(acp::STARTUP_UNAVAILABLE, now, outcomes);
            }
            acp::Update::Failure(issue, prompt_replied) => {
                self.remember_diagnostic(issue);
                if prompt_replied && self.fenced {
                    self.acknowledge();
                    self.complete(true, now, outcomes);
                } else {
                    self.lost(now, outcomes);
                }
            }
            acp::Update::Finished { failed } if self.fenced => {
                self.acknowledge();
                self.complete(failed, now, outcomes);
            }
            _ => self.lost(now, outcomes),
        }
    }

    fn accepts_vendor_frames(&self) -> bool {
        !(self.child_job.is_some() && self.snapshot.phase == Phase::Terminal)
            && self
                .children
                .as_ref()
                .is_none_or(|children| !children.completing())
    }

    fn complete(&mut self, failed: bool, now: Instant, outcomes: &mut Vec<Value>) {
        self.retire_permissions(outcomes);
        if let Some(children) = self.children.as_mut() {
            if !failed && children.busy() {
                children.hold_completion();
                return;
            }
            children.stop_all(now, false, outcomes);
        }
        if failed {
            self.publish_failure();
        }
        self.snapshot.phase = Phase::Terminal;
        self.snapshot.terminal_kind = Some(if failed {
            Terminal::Failed
        } else {
            Terminal::Completed
        });
        // A completed child can accept more prompts only when the owner has not
        // requested Stop. Drain still retires a pending interrupt without
        // changing the recorded result.
        if !failed && self.child_job.is_some() && self.interrupt_deadline.is_none() {
            self.changed();
        } else {
            self.begin_drain(now, outcomes, !failed);
        }
    }

    fn accepts_followup(&self) -> bool {
        self.link.is_some()
            && self.drain_deadline.is_none()
            && self.snapshot.phase == Phase::Terminal
            && matches!(self.snapshot.terminal_kind, Some(Terminal::Completed))
            && self.approval.is_none()
            && self.answer.is_none()
    }

    fn followup(&mut self, id: Incarnation, text: &str, now: Instant, outcomes: &mut Vec<Value>) {
        let content = vec![text.to_owned()];
        let frame = if let Some(acp) = self.acp.as_mut() {
            self.snapshot
                .vendor_session_id
                .as_deref()
                .and_then(|session| acp.prompt(session, content))
        } else {
            Some(claude::user_message(&id.to_string(), content))
        };
        self.prompt_id = id;
        self.waiting_for_replay = self.acp.is_none();
        self.acknowledged = false;
        self.snapshot.phase = if self.acp.is_some() {
            Phase::Admitted
        } else {
            self.ack_deadline = now + ACK_LIMIT;
            Phase::Streaming
        };
        self.snapshot.terminal_kind = None;
        self.changed();
        if let Some(frame) = frame {
            self.send_vendor(frame, now, outcomes);
        } else {
            self.lost(now, outcomes);
        }
    }

    fn codex_starting(&self) -> bool {
        self.codex
            .as_ref()
            .is_some_and(codex::Session::waiting_for_initialize)
    }

    fn refuse_startup(&mut self, code: Refusal, now: Instant, outcomes: &mut Vec<Value>) {
        self.refuse_startup_with_message(
            code,
            crate::workbench::owner_refusal_message(code),
            now,
            outcomes,
        );
    }

    fn refuse_startup_with_message(
        &mut self,
        code: Refusal,
        message: &str,
        now: Instant,
        outcomes: &mut Vec<Value>,
    ) {
        self.startup_refusal = Some(code);
        if self.help.is_none() && self.snapshot.agent_failure.is_none() {
            let reason = match code {
                super::auth::NOT_SIGNED_IN | super::auth::AUTH_UNAVAILABLE => FailureReason::SignIn,
                codex::IMPORT_TIMEOUT => FailureReason::Configuration,
                _ => FailureReason::AgentError,
            };
            if self.diagnostic.is_none() {
                self.diagnostic = agent_feedback::Diagnostic::read(
                    crate::workbench::owner_refusal_message(code),
                    Some(reason),
                );
            }
            self.publish_failure();
            if let Some(failure) = &mut self.snapshot.agent_failure {
                failure.code = Some(code.into());
            }
        }
        self.snapshot.phase = Phase::Terminal;
        self.snapshot.terminal_kind = Some(Terminal::Refused);
        self.event(json!({"kind":"output","text":format!("{message}\n")}));
        self.begin_drain(now, outcomes, false);
    }

    fn vendor_codex(&mut self, frame: &Value, now: Instant, outcomes: &mut Vec<Value>) {
        let update = self.codex.as_mut().expect("Codex session").update(
            frame,
            self.input.edit_mode,
            &self.cwd,
        );
        if self.interrupt_deadline.is_some()
            && !matches!(update, codex::Update::Finished(..) | codex::Update::Lost)
        {
            return;
        }
        match update {
            codex::Update::Ignore => {}
            codex::Update::Initialized => {
                self.ack_deadline = now + ACK_LIMIT;
                for message in codex::Session::initialized() {
                    self.send_vendor(message, now, outcomes);
                    if self.drain_deadline.is_some() {
                        break;
                    }
                }
            }
            codex::Update::Send(frame) => self.send_vendor(frame, now, outcomes),
            codex::Update::Ready(thread) if !self.fenced => {
                let Some(launch) = self.prepared.take() else {
                    self.lost(now, outcomes);
                    return;
                };
                self.snapshot.vendor_session_id = Some(thread.clone());
                self.fenced = true;
                let frame =
                    codex::turn_start(&thread, self.input.edit_mode, &self.cwd, launch.content);
                self.send_vendor(frame, now, outcomes);
            }
            codex::Update::Acknowledged(turn) if self.fenced => {
                self.snapshot.vendor_turn_id = Some(turn);
                self.acknowledge();
            }
            codex::Update::Text(text) if self.fenced && self.acknowledged => {
                if self.snapshot.phase != Phase::WaitingForApproval {
                    self.snapshot.phase = Phase::Streaming;
                }
                self.client_output(&text);
            }
            codex::Update::Permission(permission) if self.fenced && self.acknowledged => {
                let path = permission
                    .path
                    .as_deref()
                    .and_then(|path| self.cwd.join(path).into_os_string().into_string().ok());
                let reason = if permission.edit && permission.path.is_none() {
                    permission.action.to_owned()
                } else {
                    permission
                        .reason
                        .clone()
                        .unwrap_or_else(|| permission.action.into())
                };
                self.present_permission(
                    permission.id.to_string(),
                    path,
                    &reason,
                    permission.edit && permission.allow_offered,
                    PermissionReply::Codex(permission),
                    now,
                    outcomes,
                );
            }
            codex::Update::PermissionCleared(id) => {
                if self
                    .approval
                    .as_ref()
                    .is_some_and(|approval| approval.vendor_id == id)
                {
                    let expired = self.approval.take().expect("matched permission");
                    self.snapshot.phase = Phase::Streaming;
                    self.changed();
                    self.event(json!({"kind":"permission_resolved","permission_id":expired.id,"resolution":"expired"}));
                }
            }
            codex::Update::Finished(terminal, diagnostic) if self.fenced && self.acknowledged => {
                if matches!(terminal, Terminal::Failed) {
                    if let Some(issue) = diagnostic {
                        self.remember_diagnostic(issue);
                    }
                    self.publish_failure();
                }
                self.snapshot.phase = Phase::Terminal;
                self.snapshot.terminal_kind = Some(terminal);
                self.begin_drain(now, outcomes, matches!(terminal, Terminal::Completed));
            }
            codex::Update::Diagnostic(issue) => self.remember_diagnostic(issue),
            codex::Update::Failure(issue) => {
                self.remember_diagnostic(issue);
                self.lost(now, outcomes);
            }
            codex::Update::Refused(code) if !self.fenced => {
                self.refuse_startup(code, now, outcomes)
            }
            _ => self.lost(now, outcomes),
        }
    }

    fn send_vendor(&mut self, frame: Value, now: Instant, outcomes: &mut Vec<Value>) {
        if !self
            .link
            .as_ref()
            .is_some_and(|link| link.enqueue(frame, None))
        {
            self.lost(now, outcomes);
        }
    }

    fn acknowledge(&mut self) {
        if !self.acknowledged {
            self.acknowledged = true;
            self.snapshot.phase = Phase::Acknowledged;
            self.changed();
        }
    }

    fn permission(&mut self, frame: &Value, now: Instant, outcomes: &mut Vec<Value>) {
        let Some(vendor_id) = frame["request_id"].as_str().filter(|value| valid_id(value)) else {
            self.lost(now, outcomes);
            return;
        };
        let request = &frame["request"];
        let path = request["input"]["file_path"]
            .as_str()
            .filter(|value| valid_id(value))
            .map(str::to_owned);
        let action = match request["tool_name"].as_str() {
            Some("Write") => "Write",
            Some("Edit") => "Edit",
            _ => "Other tool",
        };
        self.present_permission(
            vendor_id.into(),
            path,
            action,
            matches!(action, "Write" | "Edit"),
            PermissionReply::Claude(request["input"].clone()),
            now,
            outcomes,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn present_permission(
        &mut self,
        vendor_id: String,
        path: Option<String>,
        action: &str,
        offers_allow: bool,
        reply: PermissionReply,
        now: Instant,
        outcomes: &mut Vec<Value>,
    ) {
        if self.approval.is_some()
            || self.answer.is_some()
            || self.input.edit_mode != EditMode::AskBeforeEditing
        {
            self.lost(now, outcomes);
            return;
        }
        let Ok(id) = new_id() else {
            self.lost(now, outcomes);
            return;
        };
        self.acknowledge();
        let review = match &reply {
            PermissionReply::Claude(input) => permission_material::claude(action, input),
            PermissionReply::Acp(permission) => permission.review.clone(),
            PermissionReply::Codex(permission) => permission.review_at(&self.cwd),
        };
        let outside = match review.as_ref().and_then(|review| review.files.as_ref()) {
            Some(files) => files.refusal.is_none().then_some(false),
            None => path
                .as_deref()
                .and_then(|value| outside_root(Path::new(value), &self.cwd)),
        };
        let can_allow = outside == Some(false) && offers_allow;
        let deny = match &reply {
            PermissionReply::Acp(permission) => {
                Some(permission.label(false).unwrap_or("Cancel request"))
            }
            PermissionReply::Codex(permission) => permission.decline_offered.then_some("Deny"),
            PermissionReply::Claude(_) => Some("Deny"),
        };
        let mut options: Vec<_> = deny
            .into_iter()
            .map(|label| json!({"choice_id":"deny","label":label}))
            .collect();
        if can_allow {
            let label = match &reply {
                PermissionReply::Acp(permission) => permission.label(true).unwrap_or("Allow once"),
                _ => "Allow once",
            };
            options.push(json!({"choice_id":"allow","label":label}));
        }
        if options.is_empty() {
            self.diagnostic =
                agent_feedback::Diagnostic::read(action, Some(FailureReason::Permission));
            self.lost(now, outcomes);
            return;
        }
        self.approval = Some(Approval {
            id,
            vendor_id,
            path: path.clone(),
            can_allow,
            reply,
        });
        self.snapshot.phase = Phase::WaitingForApproval;
        self.changed();
        let mut event = json!({
            "kind":"permission_request","permission_id":id,"child_id":null,
            "action":action,"options":options,
            "target_path":path.as_deref().map(|path| agent_feedback::display(path, 4096)),
            "target_root":self.snapshot.receipt.intended_write_folder.as_deref().map(|path| agent_feedback::display(path, 4096)),
            "outside_write_root":outside,
        });
        if let Some(review) = review {
            event["review"] = json!(review);
        }
        self.event(event);
    }

    fn answer_human(
        &mut self,
        request: Incarnation,
        permission: Incarnation,
        choice: &str,
        now: Instant,
        outcomes: &mut Vec<Value>,
    ) -> Result<(), Refusal> {
        if let Some(child) = self
            .children
            .as_mut()
            .and_then(|children| children.pending_permission(permission))
        {
            return child.answer(request, permission, choice, now, outcomes);
        }
        self.answer(request, permission, choice, now, outcomes)
    }

    fn answer(
        &mut self,
        request_id: Incarnation,
        permission: Incarnation,
        choice: &str,
        now: Instant,
        outcomes: &mut Vec<Value>,
    ) -> Result<(), Refusal> {
        let current = self
            .approval
            .as_ref()
            .filter(|value| value.id == permission)
            .ok_or("workbench_permission_stale")?;
        let allow = match choice {
            "deny" if !matches!(&current.reply, PermissionReply::Codex(permission) if !permission.decline_offered) => {
                false
            }
            "allow"
                if current.can_allow
                    && match &current.reply {
                        PermissionReply::Codex(permission) if permission.is_multi_file() => {
                            permission.file_refusal(&self.cwd).is_none()
                        }
                        _ => {
                            current
                                .path
                                .as_deref()
                                .and_then(|path| outside_root(Path::new(path), &self.cwd))
                                == Some(false)
                        }
                    } =>
            {
                true
            }
            _ => return Err("workbench_permission_choice_refused"),
        };
        let current = self.approval.take().ok_or("workbench_permission_stale")?;
        let choice = if allow { "allow" } else { "deny" };
        let answer = match &current.reply {
            PermissionReply::Claude(input) => {
                claude::permission_reply(&current.vendor_id, input, allow)
            }
            PermissionReply::Acp(permission) => permission.reply(allow),
            PermissionReply::Codex(permission) => permission.reply(allow),
        };
        if !self
            .link
            .as_ref()
            .is_some_and(|link| link.enqueue(answer, Some(current.vendor_id.clone())))
        {
            self.event(json!({"kind":"permission_resolved","permission_id":permission,"resolution":"unresolved","choice_id":choice}));
            self.lost(now, outcomes);
            return Err("workbench_permission_relay_unavailable");
        }
        self.answer = Some(PendingAnswer {
            permission,
            vendor_id: current.vendor_id,
            request_id,
            choice,
        });
        Ok(())
    }

    fn remember_diagnostic(&mut self, next: agent_feedback::Diagnostic) {
        if next.actionable() || self.diagnostic.as_ref().is_none_or(|old| !old.actionable()) {
            self.diagnostic = Some(next);
        }
    }

    fn publish_failure(&mut self) {
        self.publish_failure_with(agent_feedback::without_diagnostic);
    }

    fn publish_failure_with(&mut self, fallback: fn() -> agent_feedback::Diagnostic) {
        if self.snapshot.agent_failure.is_some() {
            return;
        }
        let observed = self.link.as_ref().and_then(Link::take_diagnostic);
        let diagnostic = match (self.diagnostic.take(), observed) {
            (Some(message), Some(terminal)) if !message.actionable() && terminal.actionable() => {
                terminal
            }
            (Some(message), _) | (None, Some(message)) => message,
            (None, None) => fallback(),
        };
        let failure = diagnostic.feedback(&self.input.adapter_id, &self.cwd);
        self.record_failure(failure);
    }

    fn record_failure(
        &mut self,
        failure: airk_core::service_events::workbench_lifecycle::WorkbenchAgentFailure,
    ) {
        if let Ok(Some(recorded)) = &mut self.recorded
            && let Ok(decision_id) = self.snapshot.receipt.process_owner_id.try_into()
        {
            recorded.decision(AgentDecision {
                decision_id,
                decision: AgentDecisionStage::Feedback {
                    reason: failure.reason,
                    message: Some(failure.message.clone()),
                },
            });
        }
        self.snapshot.agent_failure = Some(failure);
    }

    fn lost(&mut self, now: Instant, outcomes: &mut Vec<Value>) {
        if let Some(children) = &mut self.children {
            children.stop_all(now, true, outcomes);
        }
        if self.snapshot.phase != Phase::Terminal && self.snapshot.phase != Phase::Uncertain {
            self.publish_failure();
            if self.fenced {
                self.snapshot.phase = Phase::Uncertain;
                self.snapshot.uncertain_reason = Some(if self.acknowledged {
                    Uncertain::VendorCompletionMissing
                } else {
                    Uncertain::VendorAckMissing
                });
            } else {
                self.snapshot.phase = Phase::Terminal;
                self.snapshot.terminal_kind = Some(Terminal::Failed);
            }
        }
        self.begin_drain(now, outcomes, false);
    }

    fn revoke_evidence(&mut self) {
        if self.child_job.is_none()
            && let Some(evidence) = &self.evidence
        {
            evidence.revoke();
        }
        if let Some(link) = &mut self.link {
            link.revoke_evidence();
        }
    }

    fn stop(&mut self, now: Instant, owner_lost: bool, outcomes: &mut Vec<Value>) {
        self.revoke_evidence();
        if !self.active() {
            return;
        }
        if let Some(children) = &mut self.children {
            children.stop_all(now, owner_lost, outcomes);
        }
        if let Some(deadline) = self.drain_deadline {
            self.awaiting_clean_exit = false;
            self.drain_deadline = Some(deadline.min(now + DRAIN_LIMIT));
            return;
        }
        if self.interrupt_deadline.is_some() && !owner_lost {
            return;
        }
        if !owner_lost && !matches!(self.snapshot.phase, Phase::Uncertain | Phase::Terminal) {
            let interrupt = if let Some(codex) = &self.codex {
                codex
                    .interrupt()
                    .map(|frame| (frame, codex::INTERRUPT_LIMIT))
            } else if self.acp.is_none() && self.help.is_none() && self.fenced && !self.acknowledged
            {
                // The prompt is already queued, but Claude may still be initializing its
                // SDK tools. Ask the same stream to interrupt before tearing it down.
                Some((
                    claude::interrupt(&self.claude_interrupt_id()),
                    claude::INTERRUPT_LIMIT,
                ))
            } else {
                None
            };
            if let Some((frame, limit)) = interrupt {
                if !self
                    .link
                    .as_ref()
                    .is_some_and(|link| link.enqueue(frame, None))
                {
                    self.lost(now, outcomes);
                    return;
                }
                self.retire_permissions(outcomes);
                self.interrupt_deadline = Some(now + limit);
                self.snapshot.stop_status = StopStatus::Stopping;
                self.changed();
                return;
            }
        }
        if !matches!(self.snapshot.phase, Phase::Uncertain | Phase::Terminal) {
            if self.fenced && (owner_lost || !self.acknowledged) {
                self.snapshot.phase = Phase::Uncertain;
                self.snapshot.uncertain_reason = Some(if owner_lost {
                    Uncertain::OwnerLostAfterFence
                } else {
                    Uncertain::VendorAckMissing
                });
            } else {
                self.snapshot.phase = Phase::Terminal;
                self.snapshot.terminal_kind = Some(Terminal::Cancelled);
            }
        }
        self.begin_drain(now, outcomes, false);
    }

    fn retire_permissions(&mut self, outcomes: &mut Vec<Value>) {
        if let Some(pending) = self.answer.take() {
            self.event(json!({"kind":"permission_resolved","permission_id":pending.permission,"resolution":"unresolved","choice_id":pending.choice}));
            outcomes.push(reply(
                pending.request_id,
                refusal("workbench_permission_relay_unavailable"),
            ));
        }
        if let Some(approval) = self.approval.take() {
            self.event(json!({"kind":"permission_resolved","permission_id":approval.id,"resolution":"expired"}));
        }
    }

    fn begin_drain(&mut self, now: Instant, outcomes: &mut Vec<Value>, completed: bool) {
        self.revoke_evidence();
        if completed
            && self.interrupt_deadline.is_none()
            && self.drain_deadline.is_none()
            && let Some(link) = &mut self.link
        {
            link.close_input();
            self.awaiting_clean_exit = true;
        }
        self.retire_permissions(outcomes);
        self.interrupt_deadline = None;
        self.prepared = None;
        self.help = None;
        if self.link.is_some() || self.children.is_some() || self.child_job.is_some() {
            if self.drain_deadline.is_none() {
                let limit = if self.awaiting_clean_exit {
                    COMPLETED_EOF_LIMIT
                } else {
                    DRAIN_LIMIT
                };
                self.drain_deadline = Some(now + limit);
                self.snapshot.stop_status = StopStatus::Stopping;
            }
        } else if matches!(self.recorded, Ok(Some(_))) {
            self.snapshot.stop_status = StopStatus::Stopping;
        } else {
            self.snapshot.stop_status = StopStatus::Stopped;
        }
        self.changed();
    }
}

fn check_route(
    adapter_id: &str,
    history: &History,
    turn_kind: TurnKind,
    edit_mode: EditMode,
) -> Result<(), Refusal> {
    match adapter_id {
        "claude" if acp::admitted_modes("claude").contains(&edit_mode) => {}
        "claude" => return Err("workbench_edit_mode_unavailable"),
        "codex" if history == &History::Fresh => {}
        "codex" => return Err("workbench_history_binding_mismatch"),
        other => {
            let client = acp::Client::from_id(other).ok_or("workbench_route_unavailable")?;
            if !client.supported(edit_mode) {
                return Err("workbench_edit_mode_unavailable");
            }
            if history != &History::Fresh {
                return Err("workbench_history_binding_mismatch");
            }
        }
    }
    if (turn_kind == TurnKind::ReadOnly) != (edit_mode == EditMode::ReadOnly) {
        return Err("workbench_edit_mode_unavailable");
    }
    if let History::Resume { vendor_session_id } = history
        && !valid_id(vendor_session_id)
    {
        return Err("workbench_history_binding_mismatch");
    }
    Ok(())
}

fn outcome(value: WorkbenchOwnerOutcome) -> Result<Value, Refusal> {
    serde_json::to_value(value).map_err(|_| "workbench_admission_unavailable")
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 4096 && !value.contains('\0')
}

pub(super) fn outside_root(path: &Path, root: &Path) -> Option<bool> {
    use std::io::ErrorKind;

    if !path.is_absolute() {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let mut candidate = path;
    loop {
        match candidate.canonicalize() {
            Ok(resolved) if candidate == path || resolved.is_dir() => {
                return Some(!resolved.starts_with(root));
            }
            // Walk past absent components only. An existing unresolved link
            // cannot prove containment for a file that would be created.
            Err(error)
                if error.kind() == ErrorKind::NotFound
                    && candidate.file_name().is_some()
                    && candidate
                        .symlink_metadata()
                        .is_err_and(|error| error.kind() == ErrorKind::NotFound) =>
            {
                candidate = candidate.parent()?;
            }
            _ => return None,
        }
    }
}

#[cfg(all(test, windows))]
mod tests;
#[cfg(all(test, windows))]
pub(crate) use tests::{
    feedback_bridge_fixture, feedback_issue_pid, fixture_process_handle, native_handles,
    require_handles_signalled_until,
};

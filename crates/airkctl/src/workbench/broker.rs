// SPDX-License-Identifier: Apache-2.0
//! Native ownership of one Workbench host, its W4 grant, and recording authorization.
use super::claims::MAX_CLICKS;
use crate::contract::{
    MAX_REQUEST_FRAME_BYTES, MAX_RESPONSE_FRAME_BYTES,
    workbench_admission::{
        PUBLICATION_UNVERIFIED, WORKBENCH_SCOPE_CHANGED, WorkbenchAdmissionControl,
        WorkbenchPublicationBinding,
    },
    workbench_owner::{
        WorkbenchOwnerKind, WorkbenchOwnerOutcome as Outcome, WorkbenchOwnerOutputFrame,
        WorkbenchOwnerRequest as Request, WorkbenchOwnerRequestFrame,
    },
};
use airk_core::{
    combined_reads::SelectedScopeObservation,
    identity::{Incarnation, Sha256Digest},
    service::{ControlMethod, ControlResponse, ToolResponseMode, ToolSelection, WindowLease},
    workbench_packet::{TurnOutcome, TurnRequest},
};
use airk_ipc::{
    frame::{read_frame_limited, write_frame_limited},
    workbench::owner_reply_budget,
    workbench_recording::{self as wire, Authorization},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

#[cfg(windows)]
use std::os::windows::{io::AsRawHandle, process::CommandExt};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::os::{fd::OwnedFd, unix::net::UnixStream};

pub(crate) use super::window::GrantedScope;

#[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
pub(crate) mod recording_fixture;
mod terminal;
#[cfg(all(test, windows))]
mod tests;
pub use terminal::TerminalWorkbenchOwner;

const DEADLINE: Duration = Duration::from_secs(4);
// Observation and reap allowance around the host's 10 s + 30 s delivery.
const FEEDBACK_REPLY_BUDGET: Duration = Duration::from_secs(50);
const SEND_RELAY_MARGIN: Duration = Duration::from_secs(1);

fn claim_observation_cutoff(held_since: Instant) -> Instant {
    let ttl = Duration::from_millis(airk_core::workbench_admission::MAX_CLAIM_TTL_MS);
    held_since + (ttl - SEND_RELAY_MARGIN).min(DEADLINE)
}
const MAX_PENDING_REPLIES: usize = 64;
pub(crate) const CAPACITY: &str = "workbench_admission_capacity";
const MISMATCH: &str = "workbench_packet_binding_mismatch";
const LOST: &str = "workbench_owner_closed";
pub(crate) const PROTOCOL: &str = "workbench_protocol_mismatch";
pub(crate) const BUSY: &str = "workbench_owner_busy";
type Key = (Incarnation, Incarnation);
type WindowRequest<'a> = dyn Fn(ControlMethod, Option<Instant>) -> Result<ControlResponse, crate::contract::ErrorLine>
    + 'a;

pub(crate) struct WindowAuthority<'a> {
    pub instance: Incarnation,
    pub window_id: Incarnation,
    pub lease: &'a WindowLease,
    pub epoch: u64,
    pub generation: u64,
    pub scope: Option<&'a GrantedScope>,
    pub root: Option<&'a Path>,
    pub request: Option<&'a WindowRequest<'a>>,
}

impl WindowAuthority<'_> {
    fn publications(
        &self,
        scope: &SelectedScopeObservation,
    ) -> Result<WorkbenchPublicationBinding, &'static str> {
        self.publications_until(scope, None)
    }

    fn publications_until(
        &self,
        scope: &SelectedScopeObservation,
        cutoff: Option<Instant>,
    ) -> Result<WorkbenchPublicationBinding, &'static str> {
        if cutoff.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(PUBLICATION_UNVERIFIED);
        }
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        let _observation = super::i4_observation::PublicationRead::start();
        let method = ControlMethod::ToolsCall {
            tool: "airk_list_files".into(),
            arguments: WorkbenchPublicationBinding::observation_arguments(scope),
            selection: ToolSelection::Window {
                window_id: self.window_id,
                lease: self.lease.clone(),
            },
            response_mode: ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Workbench,
            read_attempt: None,
        };
        let response = match self.request {
            Some(request) => request(method, cutoff),
            None => crate::service::request_fenced_until(
                self.root.ok_or(WORKBENCH_SCOPE_CHANGED)?,
                method,
                env!("CARGO_PKG_VERSION"),
                Some(self.instance),
                cutoff,
            ),
        }
        .map_err(|error| match error.code.as_str() {
            "service_rebind_required" | "service_instance_changed" => WORKBENCH_SCOPE_CHANGED,
            "service_channel_disconnected" => "service_channel_disconnected",
            _ => PUBLICATION_UNVERIFIED,
        })?;
        match response {
            ControlResponse::ToolResult { result } => {
                WorkbenchPublicationBinding::from_snapshot_read(&result)
            }
            ControlResponse::Failure { code }
                if matches!(
                    code.as_str(),
                    "catalog_revision_changed"
                        | "service_instance_changed"
                        | "scoped_read_unavailable"
                        | "scope_refused"
                        | "window_unknown"
                        | "window_lease_invalid"
                        | "window_scope_not_granted"
                ) =>
            {
                Err(WORKBENCH_SCOPE_CHANGED)
            }
            _ => Err(PUBLICATION_UNVERIFIED),
        }
    }
}

/// A physical owner may renew its already negotiated host while another
/// broker call is still holding its foreground lock. This route only sends
/// RenewOwner and retains no host, Window lease or previous generation.
#[derive(Clone, Default)]
pub(crate) struct OwnerRenewals(Arc<Mutex<Option<RenewalTarget>>>);

struct RenewalTarget {
    epoch: u64,
    generation: u64,
    output: std::sync::Weak<Mutex<Replies>>,
}

impl OwnerRenewals {
    fn install(&self, epoch: u64, generation: u64, host: &Host) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(RenewalTarget {
            epoch,
            generation,
            output: Arc::downgrade(&host.output),
        });
    }

    pub(crate) fn close(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    pub(crate) fn renew(&self, epoch: u64, generation: u64, current: impl Fn() -> bool) -> Outcome {
        let submit = || {
            let guard = self.0.lock().map_err(|_| LOST)?;
            let target = guard.as_ref().ok_or(LOST)?;
            if !current() || target.epoch != epoch || target.generation != generation {
                return Err(LOST);
            }
            let routes = target.output.upgrade().ok_or(LOST)?;
            Ok((
                Host::write_to(&routes, Request::RenewOwner {}, None)?,
                target.output.clone(),
            ))
        };
        let (reply, original) = match submit() {
            Ok(submitted) => submitted,
            Err(code) => return refused(code),
        };
        let result = reply.recv_timeout(DEADLINE);
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !current()
            || !guard.as_ref().is_some_and(|target| {
                target.epoch == epoch
                    && target.generation == generation
                    && std::sync::Weak::ptr_eq(&original, &target.output)
            })
        {
            return refused(LOST);
        }
        match result {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(code)) => refused(code),
            Err(mpsc::RecvTimeoutError::Timeout) => refused(BUSY),
            Err(mpsc::RecvTimeoutError::Disconnected) => refused(LOST),
        }
    }
}

#[derive(Default)]
pub(crate) struct Broker {
    pub(crate) renewals: OwnerRenewals,
    host: Option<Host>,
    owner: Option<Incarnation>,
    epoch: Option<u64>,
    generation: u64,
    prepared: BTreeMap<Incarnation, Preview>,
    held: BTreeMap<Key, (Preview, Instant)>,
    spent: BTreeSet<Key>,
    recording_refusal: Option<wire::Code>,
    #[cfg(all(test, windows))]
    fixture: Option<Fixture>,
    #[cfg(all(windows, any(test, feature = "test-support")))]
    next_host: Option<Host>,
    #[cfg(all(windows, feature = "test-support"))]
    fixture_host: bool,
    #[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
    recording_fixture: Option<recording_fixture::PinnedFixture>,
}

struct Preview {
    packet: Packet,
    binding: WorkbenchPublicationBinding,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Packet {
    id: Incarnation,
    sha256: Sha256Digest,
    scope: Sha256Digest,
}

impl From<&TurnRequest> for Packet {
    fn from(request: &TurnRequest) -> Self {
        Self {
            id: request.packet_id(),
            sha256: request.packet_sha256(),
            scope: request.read_scope_id(),
        }
    }
}

/// Native sessions keep feedback and record custody on the existing owner wire.
/// Browser helper dispatch has its own caller and does not use this broker.
pub(crate) fn native_owner_request(request: &Request) -> bool {
    matches!(
        request,
        Request::Hello { .. }
            | Request::RenewOwner {}
            | Request::CloseOwner {}
            | Request::ProjectDisposition { .. }
            | Request::FeedbackForm {}
            | Request::FeedbackPrepare(_)
            | Request::FeedbackSubmit(_)
            | Request::FeedbackDiscard {}
    )
}

impl Broker {
    pub fn request(
        &mut self,
        authority: &WindowAuthority<'_>,
        kind: WorkbenchOwnerKind,
        request: Request,
        current: impl Fn() -> bool,
    ) -> Outcome {
        if !native_owner_request(&request) {
            return refused("workbench_agent_turns_retired");
        }
        self.recording_refusal = None;
        let result = self.process(authority, kind, request, &current, &Instant::now);
        result.unwrap_or_else(refused)
    }

    pub(crate) fn start_feedback(
        &mut self,
        epoch: u64,
        request: Box<airk_core::workbench_owner::WorkbenchFeedbackSubmit>,
    ) -> Result<FeedbackReply, &'static str> {
        if self.epoch != Some(epoch) || self.owner.is_none() {
            return Err(LOST);
        }
        self.host
            .as_mut()
            .ok_or(LOST)?
            .start_feedback(Request::FeedbackSubmit(request))
    }

    fn launch(&mut self, kind: WorkbenchOwnerKind) -> io::Result<Host> {
        #[cfg(all(windows, any(test, feature = "test-support")))]
        if let Some(host) = self.next_host.take() {
            return Ok(host);
        }
        #[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
        if self.recording_fixture.is_some() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Host::launch(kind)
    }

    #[cfg(all(test, windows))]
    pub(crate) fn with_owner_streams(
        input: impl io::Write + Send + 'static,
        output: impl io::Read + Send + 'static,
    ) -> io::Result<Self> {
        Ok(Self {
            next_host: Some(Host::attach(None, input, output)?),
            ..Self::default()
        })
    }

    #[cfg(all(test, windows))]
    pub(crate) fn with_feedback_fixture(mut child: Child) -> io::Result<Self> {
        let output = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(Self {
            next_host: Some(Host::attach(Some(child), input, output)?),
            ..Self::default()
        })
    }

    #[cfg(all(windows, feature = "test-support"))]
    pub(crate) fn with_scope_fixture(mut child: Child) -> io::Result<Self> {
        let output = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(Self {
            next_host: Some(Host::attach(Some(child), input, output)?),
            fixture_host: true,
            ..Self::default()
        })
    }

    #[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
    pub(crate) fn with_pinned_editor_fixture(
        fixture: recording_fixture::PinnedFixture,
    ) -> anyhow::Result<Self> {
        let mut broker = Self::with_scope_fixture(fixture.spawn_owner()?)?;
        broker.recording_fixture = Some(fixture);
        Ok(broker)
    }

    fn process(
        &mut self,
        authority: &WindowAuthority<'_>,
        kind: WorkbenchOwnerKind,
        request: Request,
        current: &impl Fn() -> bool,
        now: &impl Fn() -> Instant,
    ) -> Result<Outcome, &'static str> {
        if !current() {
            return Err(LOST);
        }
        if self.epoch != Some(authority.epoch) {
            self.close();
            self.epoch = Some(authority.epoch);
        }
        let deadline = Instant::now() + DEADLINE;
        if self.generation != authority.generation {
            self.invalidate(deadline)?;
            self.generation = authority.generation;
            if let Some(host) = &self.host {
                self.renewals
                    .install(authority.epoch, authority.generation, host);
            }
        }
        match request {
            Request::Hello {
                protocol: 1,
                owner_kind,
            } if owner_kind == kind && self.host.is_none() => {
                #[cfg(target_os = "linux")]
                airk_process::unix_peer::require_inherited_owner_proof().map_err(|error| {
                    if error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>() {
                        "workbench_owner_peer_proof_unavailable"
                    } else {
                        "workbench_owner_unverified"
                    }
                })?;
                let mut host = self
                    .launch(kind)
                    .map_err(|_| "workbench_owner_unverified")?;
                let hello = host.exchange(
                    Request::Hello {
                        protocol: 1,
                        owner_kind: kind,
                    },
                    Instant::now() + DEADLINE,
                )?;
                if let Outcome::Hello {
                    protocol: 1,
                    owner_id,
                    ..
                } = &hello
                {
                    self.renewals
                        .install(authority.epoch, authority.generation, &host);
                    self.owner = Some(*owner_id);
                    self.host = Some(host);
                }
                Ok(hello)
            }
            Request::Hello { .. } => Err("workbench_protocol_mismatch"),
            Request::PrepareTurn(mut request) => {
                let conversation = request.conversation_id;
                self.prepared.remove(&conversation);
                if !authority
                    .scope
                    .is_some_and(|grant| grant.matches(&request.captured_scope))
                {
                    self.revoke(conversation, deadline)?;
                    return Err(MISMATCH);
                }
                let binding =
                    match authority
                        .publications(&request.captured_scope)
                        .and_then(|binding| {
                            (binding.scope == request.captured_scope)
                                .then_some(binding)
                                .ok_or(WORKBENCH_SCOPE_CHANGED)
                        }) {
                        Ok(binding) => binding,
                        Err(code) => {
                            self.revoke(conversation, Instant::now() + DEADLINE)?;
                            return Err(code);
                        }
                    };
                request.preview_binding = Some(Box::new(binding.clone()));
                // The window observation has its own budget. Start the owner reply clock at relay.
                let request = Request::PrepareTurn(request);
                let reply_budget = owner_reply_budget(&request, DEADLINE);
                let outcome = self.relay(request, Instant::now() + reply_budget)?;
                if let Outcome::TurnPrepared { result, .. } = &outcome
                    && let TurnOutcome::Ready { request, .. } = &result.outcome
                {
                    self.prepared.insert(
                        conversation,
                        Preview {
                            packet: Packet::from(request.as_ref()),
                            binding,
                        },
                    );
                }
                Ok(outcome)
            }
            Request::WorkbenchAdmissionClaim(control) => match *control {
                WorkbenchAdmissionControl::Prepared {
                    conversation_id,
                    click_id,
                    packet_id,
                    current_scope,
                    preview_binding,
                    current_binding: _,
                    send_anyway,
                } => {
                    let key = (conversation_id, click_id);
                    let owner = self.owner.ok_or(LOST)?;
                    let preview = self
                        .prepared
                        .get(&conversation_id)
                        .filter(|preview| preview.packet.id == packet_id)
                        .ok_or(MISMATCH)?;
                    if self.spent.contains(&key) {
                        return Err(MISMATCH);
                    }
                    if preview.binding.scope != *current_scope
                        || !authority
                            .scope
                            .is_some_and(|grant| grant.matches(&current_scope))
                    {
                        self.revoke(conversation_id, deadline)?;
                        return Err(WORKBENCH_SCOPE_CHANGED);
                    }
                    if preview_binding
                        .as_deref()
                        .is_some_and(|echo| echo != &preview.binding)
                    {
                        self.revoke(conversation_id, deadline)?;
                        return Err(MISMATCH);
                    }
                    if self.spent.len() >= MAX_CLICKS {
                        return Err(CAPACITY);
                    }
                    let coordinates = prepared_authorization(key, preview.packet)?;
                    let packet = preview.packet;
                    let binding = preview.binding.clone();
                    let observed = match authority.publications(&current_scope) {
                        Ok(binding) => binding,
                        Err(PUBLICATION_UNVERIFIED) => binding.unobserved(),
                        Err(code) => {
                            self.revoke(conversation_id, Instant::now() + DEADLINE)?;
                            return Err(code);
                        }
                    };
                    let deadline = Instant::now() + DEADLINE;
                    // The owner may start its claim clock before the Held reply reaches us.
                    let held_since = now();
                    let held = self.relay(
                        Request::WorkbenchAdmissionClaim(Box::new(
                            WorkbenchAdmissionControl::Prepared {
                                conversation_id,
                                click_id,
                                packet_id,
                                current_scope: Box::new(observed.scope.clone()),
                                preview_binding: Some(Box::new(binding.clone())),
                                current_binding: Some(Box::new(observed)),
                                send_anyway,
                            },
                        )),
                        deadline,
                    )?;
                    if matches!(held, Outcome::WorkbenchAdmissionHeld {}) {
                        self.prepared.remove(&conversation_id);
                        self.spent.insert(key);
                        self.recording_refusal = self
                            .authorize(authority, owner, coordinates, deadline)
                            .err();
                        if !current() {
                            self.close();
                            return Err(LOST);
                        }
                        self.held
                            .insert(key, (Preview { packet, binding }, held_since));
                    }
                    Ok(held)
                }
                WorkbenchAdmissionControl::ScopeChanged {
                    owner_generation,
                    conversation_id,
                } if Some(owner_generation) == self.owner => {
                    self.revoke(conversation_id, deadline)?;
                    Ok(Outcome::WorkbenchAdmissionRevoked {})
                }
                _ => Err("workbench_owner_unverified"),
            },
            Request::Send(request) => {
                let key = (request.conversation_id, request.click_id);
                let (expected, held_since) = self.held.remove(&key).ok_or(MISMATCH)?;
                let packet: TurnRequest =
                    serde_json::from_str(request.packet.get()).map_err(|_| MISMATCH)?;
                if Packet::from(&packet) != expected.packet
                    || !authority
                        .scope
                        .is_some_and(|grant| grant.identity == expected.packet.scope)
                    || !current()
                {
                    self.revoke(key.0, deadline)?;
                    return Err(MISMATCH);
                }
                let cutoff = claim_observation_cutoff(held_since);
                let observed = if now() >= cutoff {
                    Err(PUBLICATION_UNVERIFIED)
                } else {
                    authority
                        .publications_until(&expected.binding.scope, Some(cutoff))
                        .and_then(|binding| expected.binding.snapshot_warnings(&binding))
                        .and_then(|warnings| {
                            (now() < cutoff)
                                .then_some(warnings)
                                .ok_or(PUBLICATION_UNVERIFIED)
                        })
                };
                let warnings = match observed.or_else(|code| {
                    if code == PUBLICATION_UNVERIFIED {
                        expected
                            .binding
                            .snapshot_warnings(&expected.binding.unobserved())
                    } else {
                        Err(code)
                    }
                }) {
                    Ok(warnings) => warnings,
                    Err(code) => {
                        self.revoke(key.0, Instant::now() + DEADLINE)?;
                        return Err(code);
                    }
                };
                if !current() {
                    self.close();
                    return Err(LOST);
                }
                let mut outcome = self.relay(Request::Send(request), Instant::now() + DEADLINE)?;
                if let Outcome::Turn { turn } = &mut outcome {
                    turn.snapshot_warnings = warnings;
                }
                Ok(outcome)
            }
            Request::FeedbackSubmit(_) => Err("feedback_dispatch_unavailable"),
            Request::CloseOwner {} => {
                self.renewals.close();
                let reply = self.relay(Request::CloseOwner {}, deadline);
                self.close();
                reply
            }
            request => self.relay(request, deadline),
        }
    }

    fn authorize(
        &mut self,
        authority: &WindowAuthority<'_>,
        owner: Incarnation,
        coordinates: Authorization,
        deadline: Instant,
    ) -> Result<(), wire::Code> {
        #[cfg(all(test, windows))]
        if let Some(fixture) = self.fixture.as_mut() {
            return (fixture.authorize)(authority, owner, coordinates);
        }
        #[cfg(all(windows, feature = "test-support"))]
        if self.fixture_host {
            #[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
            if let Some(fixture) = self.recording_fixture.clone() {
                if authority.scope.is_none()
                    || authority
                        .root
                        .and_then(|root| root.canonicalize().ok())
                        .as_deref()
                        != Some(fixture.control())
                {
                    return Err(wire::Code::RecordingPeerUnverified);
                }
                return crate::install::with_fixture_discovery(
                    move || fixture.discover(),
                    || authorize(authority, owner, coordinates, deadline),
                );
            }
            return Err(wire::Code::RecordingPeerUnverified);
        }
        authorize(authority, owner, coordinates, deadline)
    }

    #[cfg(test)]
    pub(crate) fn take_recording_refusal(&mut self) -> Option<wire::Code> {
        self.recording_refusal.take()
    }

    fn revoke(&mut self, conversation: Incarnation, deadline: Instant) -> Result<(), &'static str> {
        self.prepared.remove(&conversation);
        self.held.retain(|(id, _), _| *id != conversation);
        if let Some(owner_generation) = self.owner {
            self.relay(
                Request::WorkbenchAdmissionClaim(Box::new(
                    WorkbenchAdmissionControl::ScopeChanged {
                        owner_generation,
                        conversation_id: conversation,
                    },
                )),
                deadline,
            )?;
        }
        Ok(())
    }

    fn invalidate(&mut self, deadline: Instant) -> Result<(), &'static str> {
        let conversations: BTreeSet<_> = self
            .prepared
            .keys()
            .copied()
            .chain(self.held.keys().map(|key| key.0))
            .collect();
        for conversation in conversations {
            self.revoke(conversation, deadline)?;
        }
        Ok(())
    }

    fn relay(&mut self, request: Request, deadline: Instant) -> Result<Outcome, &'static str> {
        #[cfg(all(test, windows))]
        if let Some(fixture) = self.fixture.as_mut() {
            return (fixture.exchange)(request);
        }
        match self.host.as_mut().ok_or(LOST)?.exchange(request, deadline) {
            Ok(outcome) => Ok(outcome),
            Err(LOST) => {
                self.close();
                Err(LOST)
            }
            Err(code) => Err(code),
        }
    }

    pub(crate) fn close(&mut self) {
        self.renewals.close();
        self.host.take();
        self.owner = None;
        self.prepared.clear();
        self.held.clear();
    }
}

fn prepared_authorization(key: Key, packet: Packet) -> Result<Authorization, &'static str> {
    Ok(Authorization::Prepared {
        conversation_id: key.0.try_into().map_err(|_| MISMATCH)?,
        click_id: key.1.try_into().map_err(|_| MISMATCH)?,
        packet_id: packet.id,
        packet_sha256: packet.sha256,
        read_scope_id: packet.scope,
    })
}

fn authorize(
    authority: &WindowAuthority<'_>,
    owner: Incarnation,
    authorization: Authorization,
    deadline: Instant,
) -> Result<(), wire::Code> {
    use wire::Code::{
        RecordingCapacity, RecordingChallengeExpired, RecordingImageUnsupported,
        RecordingPeerUnverified,
    };
    super::recording::socket_peer_attestation()?;
    let crate::install::Discovery::Verified(install) = crate::install::discover() else {
        return Err(RecordingImageUnsupported);
    };
    if let Some(root) = authority.root {
        let runtime = root.canonicalize().map_err(|_| RecordingPeerUnverified)?;
        let installed = Path::new(&install.record.locations.state)
            .canonicalize()
            .map_err(|_| RecordingPeerUnverified)?;
        if runtime != installed {
            return Err(RecordingPeerUnverified);
        }
    }
    let id = super::protocol::new_id().map_err(|_| RecordingCapacity)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| RecordingCapacity)?;
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or(RecordingChallengeExpired)?;
    let reply = runtime
        .block_on(async {
            tokio::time::timeout(
                remaining,
                wire::authorize(
                    &install,
                    authority.instance,
                    authority.window_id,
                    authority.lease.clone(),
                    owner,
                    authorization,
                    id,
                ),
            )
            .await
        })
        .map_err(|_| RecordingChallengeExpired)?
        .map_err(|_| RecordingPeerUnverified)?;
    match reply {
        wire::Reply::Authorized {} => Ok(()),
        wire::Reply::Refused { code, .. } => Err(code),
        _ => Err(wire::Code::RecordingBindingMismatch),
    }
}

pub(crate) fn refused(code: &str) -> Outcome {
    Outcome::Refused {
        code: code.into(),
        retryable: matches!(code, PUBLICATION_UNVERIFIED | BUSY),
    }
}

type RoutedReply = Result<Outcome, &'static str>;

#[derive(Default)]
struct Replies {
    pending: BTreeMap<Incarnation, mpsc::SyncSender<RoutedReply>>,
    feedback: Option<(Incarnation, Instant)>,
    failure: Option<&'static str>,
    input: Option<mpsc::SyncSender<WorkbenchOwnerRequestFrame>>,
}

impl Replies {
    fn fail(&mut self, code: &'static str) {
        let code = *self.failure.get_or_insert(code);
        self.input.take();
        for (_, sender) in std::mem::take(&mut self.pending) {
            let _ = sender.try_send(Err(code));
        }
    }
}

fn frame_failure(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::BrokenPipe
        | io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::NotConnected => LOST,
        _ => PROTOCOL,
    }
}

struct Host {
    child: Option<Child>,
    output: Arc<Mutex<Replies>>,
}

pub(crate) struct FeedbackReply {
    answer: mpsc::Receiver<RoutedReply>,
    until: Instant,
}

impl FeedbackReply {
    pub(crate) fn wait(self) -> Outcome {
        let remaining = self.until.saturating_duration_since(Instant::now());
        match self.answer.recv_timeout(remaining) {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(PROTOCOL)) => refused(PROTOCOL),
            _ => Outcome::FeedbackSubmitted {
                result: Box::new(airk_core::workbench_owner::WorkbenchFeedbackResult {
                    status: "feedback_outcome_unknown".into(),
                    message: "The outcome is unknown. Check the tracker for the issue before trying again.".into(),
                    issue_url: None,
                }),
            },
        }
    }
}

impl Host {
    const OWNER_ARGS: [&'static str; 2] = ["workbench", "owner-stdio"];

    #[cfg(windows)]
    fn launch(kind: WorkbenchOwnerKind) -> io::Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        match kind {
            WorkbenchOwnerKind::VscodePanel => command.creation_flags(CREATE_NO_WINDOW),
            WorkbenchOwnerKind::TerminalConsole => command.creation_flags(CREATE_NEW_PROCESS_GROUP),
            WorkbenchOwnerKind::BrowserPage => return Err(io::ErrorKind::PermissionDenied.into()),
        };
        let child = command
            .args(Self::OWNER_ARGS)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        Self::from_child(child)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn launch(kind: WorkbenchOwnerKind) -> io::Result<Self> {
        if kind == WorkbenchOwnerKind::BrowserPage {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let (parent, peer) = UnixStream::pair()?;
        let input: OwnedFd = peer.try_clone()?.into();
        let output: OwnedFd = peer.into();
        let child = Command::new(std::env::current_exe()?)
            .args(Self::OWNER_ARGS)
            .stdin(Stdio::from(input))
            .stdout(Stdio::from(output))
            .stderr(Stdio::null())
            .spawn()?;
        Self::attach(Some(child), OwnerInput(parent.try_clone()?), parent)
    }

    #[cfg(windows)]
    fn from_child(mut child: Child) -> io::Result<Self> {
        let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        Self::attach(Some(child), stdin, stdout)
    }

    fn attach(
        child: Option<Child>,
        mut stdin: impl io::Write + Send + 'static,
        mut stdout: impl io::Read + Send + 'static,
    ) -> io::Result<Self> {
        let (input, requests) = mpsc::sync_channel(2);
        let output = Arc::new(Mutex::new(Replies {
            input: Some(input),
            ..Replies::default()
        }));
        let host = Self {
            child,
            output: output.clone(),
        };
        let writer_routes = output.clone();
        std::thread::Builder::new()
            .name("workbench-broker-input".into())
            .spawn(move || {
                for request in requests {
                    if !writer_routes
                        .lock()
                        .is_ok_and(|routes| routes.failure.is_none())
                    {
                        break;
                    }
                    if let Err(error) =
                        write_frame_limited(&mut stdin, &request, MAX_REQUEST_FRAME_BYTES)
                    {
                        if let Ok(mut routes) = writer_routes.lock() {
                            routes.fail(frame_failure(&error));
                        }
                        break;
                    }
                }
            })?;
        std::thread::Builder::new()
            .name("workbench-broker-output".into())
            .spawn(move || {
                loop {
                    let frame = read_frame_limited(&mut stdout, MAX_RESPONSE_FRAME_BYTES);
                    let Ok(mut routes) = output.lock() else {
                        return;
                    };
                    let reply = match frame {
                        Ok(Some(WorkbenchOwnerOutputFrame::Reply(reply))) => reply,
                        Ok(Some(WorkbenchOwnerOutputFrame::Event(_))) => continue,
                        Ok(None) => {
                            routes.fail(LOST);
                            return;
                        }
                        Err(error) => {
                            routes.fail(frame_failure(&error));
                            return;
                        }
                    };
                    let Some(sender) = routes.pending.remove(&reply.id) else {
                        routes.fail(PROTOCOL);
                        return;
                    };
                    if routes.feedback.is_some_and(|(id, _)| id == reply.id)
                        && matches!(
                            reply.outcome,
                            Outcome::FeedbackSubmitted { .. } | Outcome::Refused { .. }
                        )
                    {
                        routes.feedback = None;
                    }
                    let _ = sender.try_send(Ok(reply.outcome));
                }
            })?;
        Ok(host)
    }

    fn start_feedback(&self, request: Request) -> Result<FeedbackReply, &'static str> {
        let until = Instant::now() + FEEDBACK_REPLY_BUDGET;
        let answer = self.write(request, Some(until))?;
        Ok(FeedbackReply { answer, until })
    }

    fn exchange(&mut self, request: Request, deadline: Instant) -> Result<Outcome, &'static str> {
        let pending = self.write(request, None)?;
        pending
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => BUSY,
                mpsc::RecvTimeoutError::Disconnected => "workbench_owner_unverified",
            })?
    }

    fn write(
        &self,
        request: Request,
        feedback: Option<Instant>,
    ) -> Result<mpsc::Receiver<RoutedReply>, &'static str> {
        Self::write_to(&self.output, request, feedback)
    }

    fn write_to(
        output: &Mutex<Replies>,
        request: Request,
        feedback: Option<Instant>,
    ) -> Result<mpsc::Receiver<RoutedReply>, &'static str> {
        let id = super::protocol::new_id().map_err(|_| "workbench_owner_unverified")?;
        let request =
            serde_json::value::to_raw_value(&request).map_err(|_| "workbench_protocol_mismatch")?;
        let mut routes = output.lock().map_err(|_| "workbench_owner_unverified")?;
        if let Some(code) = routes.failure {
            return Err(code);
        }
        if routes.pending.contains_key(&id) {
            return Err("workbench_owner_unverified");
        }
        if feedback.is_some() && routes.feedback.is_some() {
            return Err("feedback_submission_in_progress");
        }
        // Keep timed-out routes until their own framed replies arrive. Bound that state.
        if routes.pending.len() >= MAX_PENDING_REPLIES {
            return Err(CAPACITY);
        }
        let (sender, pending) = mpsc::sync_channel(1);
        routes
            .input
            .as_ref()
            .ok_or(LOST)?
            .try_send(WorkbenchOwnerRequestFrame { id, request })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => CAPACITY,
                mpsc::TrySendError::Disconnected(_) => LOST,
            })?;
        routes.pending.insert(id, sender);
        if let Some(until) = feedback {
            routes.feedback = Some((id, until));
        }
        Ok(pending)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // EOF instructs the host to end its turn jobs. The host still owns
        // any admitted feedback delivery and its durable settlement.
        let feedback = self.output.lock().ok().and_then(|mut routes| {
            routes.input.take();
            routes.feedback
        });
        let Some(child) = self.child.take() else {
            return;
        };
        if let Some((_, until)) = feedback {
            // The session must not wait for delivery to settle before resolving Close.
            // If the reaper cannot start, EOF still reaches the independent host.
            let _ = std::thread::Builder::new()
                .name("workbench-broker-drain".into())
                .spawn(move || settle_host(child, until));
        } else {
            // EOF closes the owner, but its host still needs the original
            // window grant to flush interruption and drain records before it exits.
            settle_host(child, Instant::now() + DEADLINE);
        }
    }
}

#[cfg(windows)]
fn settle_host(mut child: Child, until: Instant) {
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
    let millis = until.saturating_duration_since(Instant::now()).as_millis() as u32;
    // SAFETY: the Child owns a valid process handle until it is reaped below.
    let exited = unsafe { WaitForSingleObject(child.as_raw_handle(), millis) } == WAIT_OBJECT_0;
    if !exited {
        let _ = child.kill();
    }
    let _ = child.wait();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct OwnerInput(UnixStream);

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl io::Write for OwnerInput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Drop for OwnerInput {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Write);
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn settle_host(mut child: Child, until: Instant) {
    let until = until.max(Instant::now() + Duration::from_millis(250));
    loop {
        if child.try_wait().is_ok_and(|status| status.is_some()) {
            return;
        }
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(10).min(remaining));
    }
    // Each vendor reaper retains its ownership after abrupt host death.
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(test, windows))]
type IssueAuthorization = Box<
    dyn FnMut(&WindowAuthority<'_>, Incarnation, Authorization) -> Result<(), wire::Code> + Send,
>;

#[cfg(all(test, windows))]
struct Fixture {
    exchange: Box<dyn FnMut(Request) -> Result<Outcome, &'static str> + Send>,
    authorize: IssueAuthorization,
}

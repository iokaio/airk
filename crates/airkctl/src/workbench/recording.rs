// SPDX-License-Identifier: Apache-2.0
//! The host's private I1 client. Recording failure cannot resend vendor input.
use super::native::ChildJob;
use super::{
    claude::Link,
    protocol::{History, Receipt, new_id},
};
use crate::contract::workbench_admission::WorkbenchAdmissionClaim;
use airk_core::{
    agent_assist::settings::WorkbenchChildPolicy,
    identity::{Incarnation, Sha256Digest},
    workbench_records::{Client, WorkbenchId},
};
use airk_ipc::workbench_recording::{
    self as wire, Channel, Claim, Code, Commitment, FileTime, Frame, Reply, ReplyFrame, Request,
    TurnEvidenceRequest, Witness,
};
use serde::Deserialize;
use serde_json::value::RawValue;
#[cfg(windows)]
use std::os::windows::io::AsHandle;
use std::{
    collections::BTreeMap,
    sync::{Weak, mpsc as sync},
    time::Duration,
};
use tokio::sync::mpsc;

mod activity;
use activity::ProcessActivity;

const LIMIT: Duration = Duration::from_millis(900);
type TurnKey = (WorkbenchId, WorkbenchId);
type RegisteredTurn = (WorkbenchId, Option<WorkbenchChildPolicy>);
type JobWitness = (Incarnation, Option<Weak<ChildJob>>);

pub(super) struct Recorder(mpsc::Sender<Command>);

#[derive(Clone)]
pub(super) struct EvidenceRelay {
    sender: mpsc::Sender<Command>,
    binding: wire::HostActivityBinding,
    active: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl EvidenceRelay {
    pub async fn call(&self, request: TurnEvidenceRequest) -> Result<serde_json::Value, Code> {
        if !self.active.load(std::sync::atomic::Ordering::Acquire) {
            return Err(Code::RecordingScopeStale);
        }
        let (answer, response) = tokio::sync::oneshot::channel();
        self.sender
            .try_send(Command::Evidence(self.binding, request, answer))
            .map_err(|_| Code::RecordingCapacity)?;
        let result = response.await.map_err(|_| Code::RecordingPeerUnverified)?;
        if !self.active.load(std::sync::atomic::Ordering::Acquire) {
            return Err(Code::RecordingScopeStale);
        }
        result
    }

    pub fn revoke(&self) {
        self.active
            .store(false, std::sync::atomic::Ordering::Release);
    }

    pub fn prepare(&self) -> bool {
        super::children::pipe::runtime().is_ok_and(|runtime| {
            runtime.block_on(async {
                tokio::time::timeout(
                    Duration::from_millis(2200),
                    self.call(TurnEvidenceRequest::Prepare {}),
                )
                .await
                .is_ok_and(|result| result.is_ok())
            })
        })
    }
}

#[derive(Clone, Copy)]
struct RecordingTarget {
    session: WorkbenchId,
    child: Option<WorkbenchId>,
    process_owner: Incarnation,
}

pub(super) struct RecordedTurn {
    target: RecordingTarget,
    activity: Option<ProcessActivity>,
    pub client: Client,
    pub last_vendor: Option<(String, Option<String>)>,
    pub job_sent: bool,
    pub child_policy: Option<WorkbenchChildPolicy>,
}

impl RecordedTurn {
    pub fn process_launched(&mut self) {
        if let Some(activity) = &mut self.activity {
            activity.launched();
        }
    }

    pub fn client_output(&mut self, text: &str) {
        if let Some(activity) = &mut self.activity {
            activity.output(text);
        }
    }

    pub fn process_exited(&mut self, termination: airk_core::agent_assist::receipt::Termination) {
        if let Some(activity) = &mut self.activity {
            activity.exited(termination);
        }
    }

    pub fn flush_activity(&mut self, recorder: &Recorder, finished: bool) -> bool {
        self.activity
            .as_mut()
            .is_none_or(|activity| activity.flush(recorder, finished))
    }

    pub fn child(&self, child: Incarnation, receipt: &Receipt) -> Option<Self> {
        let child = WorkbenchId::try_from(child).ok()?;
        if self.target.child.is_some()
            || child == self.target.session
            || receipt.process_owner_id == self.target.process_owner
        {
            return None;
        }
        let client = match receipt.adapter_id.as_str() {
            "claude" => Client::ClaudeCode,
            "copilot" => Client::Copilot,
            _ => return None,
        };
        Some(Self {
            activity: None,
            target: RecordingTarget {
                session: self.target.session,
                child: Some(child),
                process_owner: receipt.process_owner_id,
            },
            client,
            last_vendor: None,
            job_sent: false,
            child_policy: None,
        })
    }
}

enum Command {
    Stage(Claim, sync::SyncSender<Result<(), Code>>),
    Register(
        Claim,
        Incarnation,
        wire::Admitted,
        sync::SyncSender<Result<RegisteredTurn, Code>>,
    ),
    Address(
        Request,
        sync::SyncSender<
            Option<airk_core::service_events::workbench_lifecycle::WorkbenchRecordingAddress>,
        >,
    ),
    Job(RecordingTarget, Weak<ChildJob>),
    Vendor(RecordingTarget, Client, String, Option<String>),
    Close(RecordingTarget),
    Evidence(
        wire::HostActivityBinding,
        TurnEvidenceRequest,
        tokio::sync::oneshot::Sender<Result<serde_json::Value, Code>>,
    ),
    Activity(
        wire::HostActivityBinding,
        wire::TimedHostActivity,
        sync::SyncSender<Result<Option<airk_core::workbench_records::Capture>, Code>>,
    ),
}

struct State {
    notices: BTreeMap<TurnKey, (Incarnation, Incarnation)>,
    jobs: BTreeMap<(WorkbenchId, Option<WorkbenchId>), JobWitness>,
}

enum Open {
    Window {
        launcher_pid: u32,
        launcher_creation_filetime: FileTime,
        witness: Witness,
    },
    Browser {
        root: std::path::PathBuf,
        instance: Incarnation,
    },
}

/// Recording relies on separately accepted connections, which cannot use the
/// inherited launcher exception for kernels without a socket-bound pidfd.
pub(super) fn socket_peer_attestation() -> Result<(), Code> {
    #[cfg(target_os = "linux")]
    airk_process::unix_peer::require_socket_peer_proof().map_err(|error| {
        if error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>() {
            Code::RecordingPeerProofUnavailable
        } else {
            Code::RecordingPeerUnverified
        }
    })?;
    Ok(())
}

impl Recorder {
    #[cfg(windows)]
    pub fn start(generation: Incarnation, launcher: u32) -> Option<Self> {
        Self::spawn(generation, Self::window_open(launcher)?)
    }

    #[cfg(windows)]
    fn window_open(launcher: u32) -> Option<Open> {
        let owner = airk_process::client_owner::observe().ok()?;
        let handle = owner.windows_launcher(launcher)?;
        let creation = FileTime(airk_ipc::endpoint::process_creation_filetime(handle).ok()?);
        Some(Open::Window {
            launcher_pid: launcher,
            launcher_creation_filetime: creation,
            witness: Witness::default(),
        })
    }

    #[cfg(all(test, windows, debug_assertions, feature = "test-support"))]
    pub(super) fn start_pinned_editor(
        generation: Incarnation,
        launcher: u32,
        fixture: super::broker::recording_fixture::PinnedFixture,
    ) -> Option<Self> {
        Self::spawn_with_discovery(generation, Self::window_open(launcher)?, move || {
            fixture.discover()
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn start(
        generation: Incarnation,
        launcher: &airk_process::unix_peer::UnixPeer,
    ) -> Option<Self> {
        if !launcher.image_is_current() {
            return None;
        }
        Self::spawn(
            generation,
            Open::Window {
                launcher_pid: launcher.pid(),
                #[cfg(target_os = "macos")]
                launcher_creation_filetime: FileTime(launcher.birth()),
                #[cfg(target_os = "linux")]
                launcher_creation_filetime: FileTime::LINUX_PIDFD,
                #[cfg(target_os = "macos")]
                witness: Witness::default(),
                #[cfg(target_os = "linux")]
                witness: Witness::from_peer(launcher).ok()?,
            },
        )
    }

    pub fn start_browser(
        generation: Incarnation,
        root: std::path::PathBuf,
        instance: Incarnation,
    ) -> Option<Self> {
        Self::spawn(generation, Open::Browser { root, instance })
    }

    fn spawn(generation: Incarnation, opening: Open) -> Option<Self> {
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        if airk_process::user_folders::i4_fixture_root().is_some() {
            // The I4 reader is scoped to its owning thread. Transfer its actual
            // observation to the recorder; the normal live peer proof still runs.
            let observed = crate::install::discover();
            return Self::spawn_with_discovery(generation, opening, move || observed);
        }
        Self::spawn_with_discovery(generation, opening, crate::install::discover)
    }

    #[cfg(all(windows, test, debug_assertions))]
    pub fn start_browser_fixture(
        generation: Incarnation,
        root: std::path::PathBuf,
        instance: Incarnation,
        installed: Box<crate::install::Verified>,
    ) -> Option<Self> {
        Self::spawn_with_discovery(generation, Open::Browser { root, instance }, move || {
            crate::install::Discovery::Verified(installed)
        })
    }

    fn spawn_with_discovery(
        generation: Incarnation,
        opening: Open,
        discover: impl FnOnce() -> crate::install::Discovery + Send + 'static,
    ) -> Option<Self> {
        let (send, receive) = mpsc::channel(8);
        std::thread::Builder::new()
            .name("workbench-recording".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                let _ = runtime.block_on(run(generation, opening, receive, discover()));
            })
            .ok()?;
        Some(Self(send))
    }

    pub fn address(
        &self,
        receipt: &Receipt,
    ) -> Option<airk_core::service_events::workbench_lifecycle::WorkbenchRecordingAddress> {
        let (tx, rx) = sync::sync_channel(1);
        let request = Request::ReadTurn {
            conversation_id: receipt.conversation_id.try_into().ok()?,
            click_id: receipt.click_id.try_into().ok()?,
            process_owner_id: receipt.process_owner_id,
        };
        self.0.try_send(Command::Address(request, tx)).ok()?;
        rx.recv_timeout(LIMIT).ok().flatten()
    }

    pub fn stage(&self, claim: Claim) -> Result<(), Code> {
        let (tx, rx) = sync::sync_channel(1);
        self.0
            .try_send(Command::Stage(claim, tx))
            .map_err(|_| Code::RecordingPeerUnverified)?;
        rx.recv_timeout(LIMIT)
            .map_err(|_| Code::RecordingPeerUnverified)?
    }

    pub fn register(
        &self,
        claim: Claim,
        receipt: &Receipt,
        cwd: &std::path::Path,
    ) -> Result<RecordedTurn, Code> {
        let unavailable = Code::RecordingPeerUnverified;
        let client = match receipt.adapter_id.as_str() {
            "claude" => Client::ClaudeCode,
            "codex" => Client::Codex,
            "copilot" => Client::Copilot,
            "grok" => Client::Grok,
            "antigravity" | "agy" => Client::Antigravity,
            _ => return Err(unavailable),
        };
        let expected_vendor_session_id = match &receipt.history {
            History::Fresh => None,
            History::Resume { vendor_session_id } => Some(vendor_session_id.clone()),
        };
        let admitted = wire::Admitted {
            client,
            working_directory: cwd.to_str().ok_or(unavailable)?.to_owned(),
            read_only_turn: receipt.intended_write_folder.is_none()
                || receipt.effective_edit_mode
                    == airk_core::workbench_admission::EditMode::ReadOnly,
            capture_child_policy: receipt.allow_subagents,
            expected_vendor_session_id,
        };
        let (tx, rx) = sync::sync_channel(1);
        self.0
            .try_send(Command::Register(
                claim,
                receipt.process_owner_id,
                admitted,
                tx,
            ))
            .map_err(|_| unavailable)?;
        let (session, child_policy) = rx.recv_timeout(LIMIT).map_err(|_| unavailable)??;
        Ok(RecordedTurn {
            activity: Some(ProcessActivity::new(wire::HostActivityBinding {
                conversation_id: claim.conversation_id,
                click_id: claim.click_id,
                process_owner_id: receipt.process_owner_id,
                session_id: session,
            })),
            target: RecordingTarget {
                session,
                child: None,
                process_owner: receipt.process_owner_id,
            },
            client,
            last_vendor: None,
            job_sent: false,
            child_policy,
        })
    }

    pub fn evidence(&self, turn: &RecordedTurn, receipt: &Receipt) -> Option<EvidenceRelay> {
        Some(EvidenceRelay {
            sender: self.0.clone(),
            active: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            binding: wire::HostActivityBinding {
                conversation_id: receipt.conversation_id.try_into().ok()?,
                click_id: receipt.click_id.try_into().ok()?,
                session_id: turn.target.session,
                process_owner_id: turn.target.process_owner,
            },
        })
    }

    pub fn observe(
        &self,
        recorded: &mut RecordedTurn,
        link: Option<&Link>,
        session: Option<&str>,
        turn: Option<&str>,
    ) {
        if !recorded.job_sent
            && let Some(link) = link
        {
            recorded.job_sent = self
                .0
                .try_send(Command::Job(recorded.target, link.job_observer()))
                .is_ok();
        }
        if let Some(session) = session
            && !recorded
                .last_vendor
                .as_ref()
                .is_some_and(|(prev, kind)| prev == session && kind.as_deref() == turn)
            && self
                .0
                .try_send(Command::Vendor(
                    recorded.target,
                    recorded.client,
                    session.into(),
                    turn.map(str::to_owned),
                ))
                .is_ok()
        {
            recorded.last_vendor = Some((session.into(), turn.map(str::to_owned)));
        }
    }

    pub fn close(&self, turn: &RecordedTurn) -> bool {
        self.0.try_send(Command::Close(turn.target)).is_ok() || self.0.is_closed()
    }
}

pub(super) fn child_limit(
    policy: Result<Option<&WorkbenchChildPolicy>, Code>,
) -> Result<u32, &'static str> {
    match policy {
        Ok(Some(policy)) if policy.initial_child_count == 0 && policy.child_limit > 0 => {
            Ok(policy.child_limit)
        }
        Err(Code::RecordingChildLimitCautionRequired) => {
            Err("workbench_child_limit_caution_required")
        }
        _ => Err("workbench_settings_unavailable"),
    }
}

pub(super) fn prepared(claim: &WorkbenchAdmissionClaim) -> Option<Claim> {
    commitment(
        claim,
        Commitment::prepared(
            claim.owner_generation,
            claim.claim_id,
            claim.packet.packet_id(),
            claim.packet.packet_sha256(),
        ),
    )
}

pub(super) fn transfer(claim: &WorkbenchAdmissionClaim, request: &RawValue) -> Option<Claim> {
    use sha2::{Digest, Sha256};
    #[derive(Deserialize)]
    struct Envelope<'a> {
        #[serde(borrow)]
        workbench_admission_claim: Transfer<'a>,
    }
    #[derive(Deserialize)]
    struct Transfer<'a> {
        #[serde(borrow)]
        transfer: Payload<'a>,
    }
    #[derive(Deserialize)]
    struct Payload<'a> {
        #[serde(borrow)]
        claim: &'a RawValue,
    }
    let raw: Envelope<'_> = serde_json::from_str(request.get()).ok()?;
    let claim_transfer_sha256 = Sha256Digest::from_bytes(
        Sha256::digest(
            raw.workbench_admission_claim
                .transfer
                .claim
                .get()
                .as_bytes(),
        )
        .into(),
    );
    commitment(
        claim,
        Commitment::Transfer {
            claim_transfer_sha256,
        },
    )
}

fn commitment(claim: &WorkbenchAdmissionClaim, commitment: Commitment) -> Option<Claim> {
    Some(Claim {
        claim_id: claim.claim_id,
        conversation_id: claim.conversation_id.try_into().ok()?,
        click_id: claim.click_id.try_into().ok()?,
        packet_id: claim.packet.packet_id(),
        packet_sha256: claim.packet.packet_sha256(),
        read_scope_id: claim.packet.read_scope_id(),
        commitment,
    })
}

async fn run(
    owner_generation: Incarnation,
    opening: Open,
    mut inbox: mpsc::Receiver<Command>,
    discovery: crate::install::Discovery,
) -> anyhow::Result<()> {
    let crate::install::Discovery::Verified(installation) = discovery else {
        return Ok(());
    };
    if std::env::current_exe()?.canonicalize()? != installation.airkctl.canonicalize()? {
        return Ok(());
    }
    if let Open::Browser { root, .. } = &opening {
        anyhow::ensure!(
            root.canonicalize()?
                == std::path::Path::new(&installation.record.locations.state).canonicalize()?,
            "Workbench browser recording installation differs"
        );
    }
    let (mut channel, expected_instance) = wire::connect_verified(&installation).await?;
    let (request, witness) = match opening {
        Open::Window {
            launcher_pid,
            launcher_creation_filetime,
            witness,
        } => (
            Request::Open {
                expected_instance,
                owner_generation,
                launcher_pid,
                launcher_creation_filetime,
            },
            witness,
        ),
        Open::Browser { instance, .. } => {
            anyhow::ensure!(
                instance == expected_instance,
                "Workbench browser recording instance changed"
            );
            (
                Request::OpenBrowserHelper {
                    expected_instance,
                    owner_generation,
                },
                Witness::default(),
            )
        }
    };
    let mut state = State {
        notices: BTreeMap::new(),
        jobs: BTreeMap::new(),
    };
    let opened = state
        .exchange_with_witness(&mut channel, request, witness)
        .await?;
    if opened != (Reply::Opened {}) {
        return Ok(());
    }

    loop {
        tokio::select! {
            pushed = channel.next_with_witness() => match pushed? {
                Some((Frame::Request(request), witness)) => {
                    let reply = state.reply(request.request, witness);
                    channel.write(&ReplyFrame::new(request.id, reply)).await?;
                }
                Some((Frame::Reply(_), _)) => anyhow::bail!("unexpected recording reply"),
                None => break,
            },
            command = inbox.recv() => match command {
                Some(command) => state.command(&mut channel, command).await?,
                None => break,
            },
        }
    }
    Ok(())
}

impl State {
    async fn exchange(&mut self, channel: &mut Channel, request: Request) -> anyhow::Result<Reply> {
        self.exchange_with_witness(channel, request, Witness::default())
            .await
    }

    async fn exchange_with_witness(
        &mut self,
        channel: &mut Channel,
        request: Request,
        witness: Witness,
    ) -> anyhow::Result<Reply> {
        let id = new_id().map_err(anyhow::Error::msg)?;
        channel
            .exchange_with_witness(id, request, witness, LIMIT, |request, witness| {
                Ok(self.reply(request, witness))
            })
            .await
    }

    fn reply(&mut self, request: Request, witness: Witness) -> Reply {
        if !matches!(request, Request::CheckHookMembership { .. }) && witness.check_empty().is_err()
        {
            return Code::RecordingPeerUnverified.into();
        }
        match request {
            Request::TurnChallenge {
                challenge_id,
                claim_id,
                conversation_id,
                click_id,
            } => {
                let key = (conversation_id, click_id);
                if challenge_id.as_bytes() == &[0; 16]
                    || self.notices.contains_key(&key)
                    || self.notices.len() >= 64
                {
                    return Code::RecordingChallengeStale.into();
                }
                self.notices.insert(key, (challenge_id, claim_id));
                Reply::ChallengeReceived {}
            }
            Request::CheckHookMembership {
                membership_id,
                session_id,
                process_owner_id,
                child_id,
                hook_pid,
                hook_creation_filetime,
            } => {
                let Some(job) = self
                    .jobs
                    .get(&(session_id, child_id))
                    .filter(|(owner, _)| {
                        *owner == process_owner_id && membership_id.as_bytes() != &[0; 16]
                    })
                    .and_then(|(_, job)| job.as_ref()?.upgrade())
                else {
                    return Reply::HookMembership { member: false };
                };
                match member(&job, hook_pid, hook_creation_filetime.0, witness) {
                    Ok(member) => Reply::HookMembership { member },
                    Err(code) => code.into(),
                }
            }
            _ => Code::RecordingPeerUnverified.into(),
        }
    }

    async fn register(
        &mut self,
        channel: &mut Channel,
        claim: Claim,
        process_owner_id: Incarnation,
        admitted: wire::Admitted,
    ) -> anyhow::Result<Result<RegisteredTurn, Code>> {
        let Some((challenge_id, claim_id)) = self.notices.remove(&claim.key()) else {
            return Ok(Err(Code::RecordingChallengeStale));
        };
        if claim_id != claim.claim_id {
            return Ok(Err(Code::RecordingChallengeStale));
        }
        if self.jobs.len() >= 64 {
            return Ok(Err(Code::RecordingCapacity));
        }
        let required = admitted.capture_child_policy;
        let registered = self
            .exchange(
                channel,
                Request::RegisterTurn {
                    challenge_id,
                    process_owner_id,
                    claim,
                    admitted,
                },
            )
            .await?;
        match registered {
            Reply::TurnRegistered {
                session_id,
                child_policy,
                ..
            } => {
                if required && child_limit(Ok(child_policy.as_ref())).is_err() {
                    self.close_registration(channel, session_id).await?;
                    return Ok(Err(Code::RecordingChildSettingsUnavailable));
                }
                self.jobs
                    .insert((session_id, None), (process_owner_id, Some(Weak::new())));
                Ok(Ok((session_id, child_policy)))
            }
            Reply::Refused { code, .. } => Ok(Err(code)),
            _ => Ok(Err(Code::RecordingBindingMismatch)),
        }
    }

    async fn close_registration(
        &mut self,
        channel: &mut Channel,
        session_id: WorkbenchId,
    ) -> anyhow::Result<()> {
        self.jobs.retain(|(session, _), _| *session != session_id);
        let reply = self
            .exchange(channel, Request::CloseTurn { session_id })
            .await?;
        // If closure is unconfirmed, losing the private connection also drops
        // every live service registration under this recorder.
        anyhow::ensure!(
            matches!(reply, Reply::TurnClosed {}),
            "recording close unconfirmed"
        );
        Ok(())
    }

    fn bind_job(&mut self, target: RecordingTarget, job: Weak<ChildJob>) {
        if job.strong_count() == 0 {
            return;
        }
        let key = (target.session, target.child);
        if self.jobs.iter().any(|(other, (owner, witness))| {
            *other != key
                && (*owner == target.process_owner
                    || witness
                        .as_ref()
                        .is_some_and(|observed| observed.ptr_eq(&job)))
        }) {
            return;
        }
        if let Some((owner, Some(observed))) = self.jobs.get_mut(&key) {
            if *owner == target.process_owner && observed.ptr_eq(&Weak::new()) {
                *observed = job;
            }
        } else if !self.jobs.contains_key(&key)
            && target.child.is_some()
            && self
                .jobs
                .get(&(target.session, None))
                .is_some_and(|(_, parent)| {
                    parent
                        .as_ref()
                        .is_some_and(|parent| parent.strong_count() != 0)
                })
            && self.jobs.len() < 64
        {
            self.jobs.insert(key, (target.process_owner, Some(job)));
        }
    }

    fn close_child_job(&mut self, target: RecordingTarget) -> bool {
        let key = (target.session, target.child);
        if let Some((owner, job)) = self.jobs.get_mut(&key) {
            return *owner == target.process_owner && job.take().is_some();
        }
        if self.jobs.contains_key(&(target.session, None)) && self.jobs.len() < 64 {
            self.jobs.insert(key, (target.process_owner, None));
        }
        false
    }

    async fn command(&mut self, channel: &mut Channel, command: Command) -> anyhow::Result<()> {
        match command {
            Command::Stage(claim, reply) => {
                let result = match self
                    .exchange(channel, Request::StagePrepared { claim })
                    .await?
                {
                    Reply::PreparedStaged {} => Ok(()),
                    Reply::Refused { code, .. } => Err(code),
                    _ => Err(Code::RecordingBindingMismatch),
                };
                let _ = reply.send(result);
            }
            Command::Address(request, reply) => {
                let address = match self.exchange(channel, request).await? {
                    Reply::TurnRegistered {
                        session_id,
                        recording_index: Some(index_id),
                        write_folder_outside_project,
                        ..
                    } => Some(
                        airk_core::service_events::workbench_lifecycle::WorkbenchRecordingAddress {
                            index_id,
                            session_id,
                            write_folder_outside_project,
                        },
                    ),
                    _ => None,
                };
                let _ = reply.send(address);
            }
            Command::Register(claim, process_owner_id, admitted, reply) => {
                let registered = self
                    .register(channel, claim, process_owner_id, admitted)
                    .await?;
                if let Err(error) = reply.send(registered)
                    && let Ok((session_id, _)) = error.0
                {
                    self.close_registration(channel, session_id).await?;
                }
            }
            Command::Evidence(binding, request, answer) => {
                if !answer.is_closed() {
                    let id = new_id().map_err(anyhow::Error::msg)?;
                    let observed = channel
                        .exchange_with_witness(
                            id,
                            Request::TurnEvidence { binding, request },
                            Witness::default(),
                            Duration::from_secs(14),
                            |request, witness| Ok(self.reply(request, witness)),
                        )
                        .await;
                    let result = match observed? {
                        Reply::TurnEvidence { result } => Ok(result),
                        Reply::Refused { code, .. } => Err(code),
                        _ => Err(Code::RecordingBindingMismatch),
                    };
                    let _ = answer.send(result);
                }
            }
            Command::Job(target, job) => self.bind_job(target, job),
            Command::Vendor(target, client, vendor_session_id, vendor_turn_id) => {
                let key = (target.session, target.child);
                if self
                    .jobs
                    .get(&key)
                    .is_some_and(|(owner, job)| *owner == target.process_owner && job.is_some())
                {
                    let request = match target.child {
                        Some(child_id) => Request::BindChildParticipant {
                            session_id: target.session,
                            child_id,
                            process_owner_id: target.process_owner,
                            client,
                            vendor_session_id,
                        },
                        None => Request::BindParticipant {
                            session_id: target.session,
                            child_id: None,
                            client,
                            vendor_session_id,
                            vendor_turn_id,
                            vendor_child_id: None,
                        },
                    };
                    self.exchange(channel, request).await?;
                }
            }
            Command::Activity(binding, observation, reply) => {
                let outcome = match self
                    .exchange(
                        channel,
                        Request::ReportHostActivity {
                            binding,
                            observation,
                        },
                    )
                    .await?
                {
                    Reply::HostActivityAccepted { capture } => Ok(capture),
                    Reply::Refused { code, .. } => Err(code),
                    _ => Err(Code::RecordingBindingMismatch),
                };
                let _ = reply.send(outcome);
            }
            Command::Close(target) => {
                if let Some(child_id) = target.child {
                    if self.close_child_job(target) {
                        self.exchange(
                            channel,
                            Request::CloseChild {
                                session_id: target.session,
                                child_id,
                                process_owner_id: target.process_owner,
                            },
                        )
                        .await?;
                    }
                } else {
                    self.close_registration(channel, target.session).await?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn member(job: &ChildJob, pid: u32, creation: u64, witness: Witness) -> Result<bool, Code> {
    witness
        .check_empty()
        .map_err(|_| Code::RecordingPeerUnverified)?;
    Ok(airk_ipc::endpoint::open_verified_process(pid, creation)
        .is_ok_and(|peer| job.contains_live_process(peer.as_handle())))
}

#[cfg(target_os = "macos")]
fn member(job: &ChildJob, pid: u32, creation: u64, witness: Witness) -> Result<bool, Code> {
    witness
        .check_empty()
        .map_err(|_| Code::RecordingPeerUnverified)?;
    Ok(airk_process::unix_peer::UnixPeer::open(pid)
        .is_ok_and(|peer| peer.birth() == creation && job.contains_live_process(&peer)))
}

#[cfg(target_os = "linux")]
fn member(job: &ChildJob, pid: u32, creation: u64, witness: Witness) -> Result<bool, Code> {
    if creation != FileTime::LINUX_PIDFD.0 {
        return Err(Code::RecordingPeerUnverified);
    }
    let peer = witness.into_peer(pid).map_err(|error| {
        if error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>() {
            Code::RecordingPeerProofUnavailable
        } else {
            Code::RecordingPeerUnverified
        }
    })?;
    Ok(job.contains_live_process(&peer))
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn pid_reuse_recording_membership_requires_a_live_relayed_pidfd() -> anyhow::Result<()> {
    use airk_ipc::endpoint::NativePeer;
    use std::process::{Command, Stdio};
    let job = ChildJob::unassigned()?;
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let peer = NativePeer::from_child(&mut child)?;
    let pid = peer.pid();
    let relayed = Witness::from_peer(&peer)?;
    assert_eq!(
        member(
            &job,
            pid,
            FileTime::LINUX_PIDFD.0,
            Witness::from_peer(&peer)?
        ),
        Ok(false)
    );
    assert_eq!(
        member(&job, pid, FileTime::LINUX_PIDFD.0, Witness::default()),
        Err(Code::RecordingPeerProofUnavailable)
    );
    drop(child.stdin.take());
    assert!(child.wait()?.success());
    assert_eq!(
        member(&job, pid, FileTime::LINUX_PIDFD.0, relayed),
        Err(Code::RecordingPeerUnverified)
    );
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{
        io::Read,
        os::windows::io::{FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    #[test]
    #[ignore = "spawned as a deterministic member of the test Job"]
    fn membership_fixture() {
        assert_eq!(std::io::stdin().read(&mut [0u8; 1]).unwrap(), 0);
    }

    #[test]
    fn hook_membership_refuses_foreign_job_wrong_birth_and_exited_member() -> anyhow::Result<()> {
        let job = ChildJob::unassigned()?;
        let foreign = ChildJob::unassigned()?;
        let exe = std::env::current_exe()?;
        let cwd = std::env::temp_dir();
        let args = [
            "--ignored",
            "--exact",
            "workbench::recording::tests::membership_fixture",
        ]
        .map(String::from);
        let mut child = job.spawn_guarded_command(&exe, &args, &cwd, &BTreeMap::new())?;
        let pid = child.id();
        // SAFETY: this test retains the owned child until every assertion settles.
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        assert!(!raw.is_null());
        // SAFETY: successful OpenProcess transfers this handle into the test.
        let retained = unsafe { OwnedHandle::from_raw_handle(raw) };
        let birth = airk_ipc::endpoint::process_creation_filetime(retained.as_handle())?;
        assert_eq!(member(&job, pid, birth, Witness::default()), Ok(true));
        assert_eq!(member(&foreign, pid, birth, Witness::default()), Ok(false));
        assert_eq!(member(&job, pid, birth + 1, Witness::default()), Ok(false));
        drop(child.stdin.take());
        assert!(child.wait()?.success());
        assert_eq!(member(&job, pid, birth, Witness::default()), Ok(false));
        assert!(!job.contains_live_process(retained.as_handle()));
        Ok(())
    }

    #[test]
    fn prepared_recording_frames_register_only_the_accepted_single_use_challenge()
    -> anyhow::Result<()> {
        use airk_ipc::endpoint::{Listener, connect};
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let value = |byte| Incarnation::from_bytes([byte; 16]);
            let session = value(1).try_into()?;
            let address = format!(
                r"\\.\pipe\airk-1.4-wb-issuer-test-{}",
                new_id().map_err(anyhow::Error::msg)?
            );
            let mut listener = Listener::bind(&address)?;
            let (client, server) = tokio::try_join!(connect(&address), listener.accept())?;
            let mut client = Channel::new(client);
            let mut server = Channel::new(server);
            let mut host = State {
                notices: BTreeMap::new(),
                jobs: BTreeMap::new(),
            };
            let mut claim = Claim {
                claim_id: value(2),
                conversation_id: value(3).try_into()?,
                click_id: value(4).try_into()?,
                packet_id: value(5),
                packet_sha256: Sha256Digest::from_bytes([6; 32]),
                read_scope_id: Sha256Digest::from_bytes([7; 32]),
                commitment: Commitment::prepared(
                    value(8),
                    value(2),
                    value(5),
                    Sha256Digest::from_bytes([6; 32]),
                ),
            };
            let (answer, staged) = sync::sync_channel(1);
            let outcome = host.command(&mut client, Command::Stage(claim, answer));
            let service = async {
                let Some(Frame::Request(frame)) = server.next().await? else {
                    anyhow::bail!("expected StagePrepared");
                };
                let Request::StagePrepared { claim: submitted } = frame.request else {
                    anyhow::bail!("expected StagePrepared");
                };
                assert_eq!(submitted, claim);
                server
                    .write(&ReplyFrame::new(frame.id, Code::RecordingScopeStale.into()))
                    .await
            };
            let (client_result, server_result) = tokio::join!(outcome, service);
            client_result?;
            server_result?;
            assert_eq!(staged.try_recv()?, Err(Code::RecordingScopeStale));
            assert!(host.notices.is_empty());

            claim.click_id = value(9).try_into()?;
            let (answer, staged) = sync::sync_channel(1);
            let outcome = host.command(&mut client, Command::Stage(claim, answer));
            let service = async {
                let Some(Frame::Request(frame)) = server.next().await? else {
                    anyhow::bail!("expected StagePrepared");
                };
                let Request::StagePrepared { claim: submitted } = frame.request else {
                    anyhow::bail!("expected StagePrepared");
                };
                assert_eq!(submitted, claim);
                let noticed = server
                    .exchange(
                        value(10),
                        Request::TurnChallenge {
                            challenge_id: value(11),
                            claim_id: claim.claim_id,
                            conversation_id: claim.conversation_id,
                            click_id: claim.click_id,
                        },
                        LIMIT,
                        |_| panic!("unexpected recorder push"),
                    )
                    .await?;
                assert_eq!(noticed, Reply::ChallengeReceived {});
                server
                    .write(&ReplyFrame::new(frame.id, Reply::PreparedStaged {}))
                    .await
            };
            let (client_result, server_result) = tokio::join!(outcome, service);
            client_result?;
            server_result?;
            assert_eq!(staged.try_recv()?, Ok(()));

            let admitted = || wire::Admitted {
                client: Client::ClaudeCode,
                working_directory: "fixture".into(),
                read_only_turn: false,
                capture_child_policy: false,
                expected_vendor_session_id: None,
            };
            let outcome = host.register(&mut client, claim, value(12), admitted());
            let service = async {
                let Some(Frame::Request(frame)) = server.next().await? else {
                    anyhow::bail!("expected RegisterTurn");
                };
                let Request::RegisterTurn {
                    challenge_id,
                    process_owner_id,
                    claim: registered,
                    ..
                } = frame.request
                else {
                    anyhow::bail!("expected RegisterTurn");
                };
                assert_eq!(challenge_id, value(11));
                assert_eq!(process_owner_id, value(12));
                assert_eq!(registered, claim);
                server
                    .write(&ReplyFrame::new(
                        frame.id,
                        Reply::TurnRegistered {
                            session_id: session,
                            recording_index: None,
                            write_folder_outside_project: false,
                            child_policy: None,
                        },
                    ))
                    .await
            };
            let (registered, server_result) = tokio::join!(outcome, service);
            server_result?;
            assert_eq!(registered?.expect("authorized recording").0, session);
            let replay = host
                .register(&mut client, claim, value(12), admitted())
                .await?;
            assert!(matches!(replay, Err(Code::RecordingChallengeStale)));
            assert_eq!(host.jobs.len(), 1);
            Ok(())
        })
    }

    #[test]
    fn child_registration_closes_missing_policy_and_preserves_caution_refusal() -> anyhow::Result<()>
    {
        use airk_ipc::endpoint::{Listener, connect};
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let value = |byte| Incarnation::from_bytes([byte; 16]);
            let session: WorkbenchId = value(1).try_into()?;
            let mut state = State { notices: BTreeMap::new(), jobs: BTreeMap::new() };
            let address = format!(r"\\.\pipe\airk-1.4-wb-recording-test-{}", new_id().map_err(anyhow::Error::msg)?);
            let mut listener = Listener::bind(&address)?;
            let (client, server) = tokio::join!(connect(&address), listener.accept());
            let mut client = Channel::new(client?);
            let mut server = Channel::new(server?);

            for caution in [false, true] {
                let claim = Claim {
                    claim_id: value(2),
                    conversation_id: value(3).try_into()?,
                    click_id: value(4).try_into()?,
                    packet_id: value(5),
                    packet_sha256: Sha256Digest::from_bytes([6; 32]),
                    read_scope_id: Sha256Digest::from_bytes([7; 32]),
                    commitment: Commitment::prepared(value(8), value(2), value(5), Sha256Digest::from_bytes([6; 32])),
                };
                state.notices.insert(claim.key(), (value(9), claim.claim_id));
                let admitted = wire::Admitted {
                    client: Client::ClaudeCode, working_directory: "fixture".into(), read_only_turn: false,
                    capture_child_policy: true, expected_vendor_session_id: None,
                };
                let request = state.register(&mut client, claim, value(10), admitted);
                let responds = async {
                    let Some(Frame::Request(register)) = server.next().await? else {
                        anyhow::bail!("expected registration");
                    };
                    assert!(matches!(register.request, Request::RegisterTurn { .. }));
                    let reply = if caution { Code::RecordingChildLimitCautionRequired.into() }
                        else { Reply::TurnRegistered { session_id: session, child_policy: None, recording_index:None, write_folder_outside_project:false } };
                    server.write(&ReplyFrame::new(register.id, reply)).await?;
                    if !caution {
                        let Some(Frame::Request(close)) = server.next().await? else {
                            anyhow::bail!("missing close for rejected registration");
                        };
                        assert!(matches!(close.request, Request::CloseTurn { session_id } if session_id == session));
                        server.write(&ReplyFrame::new(close.id, Reply::TurnClosed {})).await?;
                    }
                    Ok::<(), anyhow::Error>(())
                };
                let (registered, service) = tokio::time::timeout(
                    Duration::from_secs(3), async { tokio::join!(request, responds) },
                ).await?;
                service?;
                let code = registered?.expect_err("child settings must refuse registration");
                let expected = if caution { "workbench_child_limit_caution_required" }
                    else { "workbench_settings_unavailable" };
                assert_eq!(child_limit(Err(code)), Err(expected));
                assert!(state.jobs.is_empty());
            }
            Ok(())
        })
    }

    #[test]
    fn child_recording_checks_the_exact_leaf_and_process_owner() -> anyhow::Result<()> {
        let outer = ChildJob::unassigned()?;
        let coordinator = std::sync::Arc::new(ChildJob::unassigned()?);
        let child_job = std::sync::Arc::new(ChildJob::unassigned()?);
        let exe = std::env::current_exe()?;
        let cwd = std::env::temp_dir();
        let args = [
            "--ignored",
            "--exact",
            "workbench::recording::tests::membership_fixture",
        ]
        .map(String::from);
        let mut parent = coordinator.spawn_guarded_nested_command(
            &outer,
            &exe,
            &args,
            &cwd,
            &BTreeMap::new(),
        )?;
        let mut child =
            child_job.spawn_guarded_nested_command(&outer, &exe, &args, &cwd, &BTreeMap::new())?;
        let session = WorkbenchId::try_from(Incarnation::from_bytes([1; 16]))?;
        let child_id = WorkbenchId::try_from(Incarnation::from_bytes([2; 16]))?;
        let parent_owner = Incarnation::from_bytes([3; 16]);
        let child_owner = Incarnation::from_bytes([4; 16]);
        let mut state = State {
            notices: BTreeMap::new(),
            jobs: BTreeMap::from([
                (
                    (session, None),
                    (parent_owner, Some(std::sync::Arc::downgrade(&coordinator))),
                ),
                (
                    (session, Some(child_id)),
                    (child_owner, Some(std::sync::Arc::downgrade(&child_job))),
                ),
            ]),
        };
        let identity =
            |process: &airk_process::child_job::AtomicJobChild| -> anyhow::Result<(u32, FileTime)> {
                let pid = process.id();
                // SAFETY: both fixture processes have a retained job and still wait on stdin.
                let handle = unsafe {
                    OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                        0,
                        pid,
                    )
                };
                anyhow::ensure!(!handle.is_null());
                // SAFETY: successful OpenProcess returned a real owned handle.
                let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
                Ok((
                    pid,
                    FileTime(airk_ipc::endpoint::process_creation_filetime(
                        handle.as_handle(),
                    )?),
                ))
            };
        let query =
            |process: (u32, FileTime), child_id, process_owner_id| Request::CheckHookMembership {
                membership_id: Incarnation::from_bytes([5; 16]),
                session_id: session,
                process_owner_id,
                child_id,
                hook_pid: process.0,
                hook_creation_filetime: process.1,
            };
        assert_eq!(
            state.reply(
                query(identity(&child)?, Some(child_id), child_owner),
                Witness::default()
            ),
            Reply::HookMembership { member: true }
        );
        assert_eq!(
            state.reply(
                query(identity(&parent)?, Some(child_id), child_owner),
                Witness::default()
            ),
            Reply::HookMembership { member: false }
        );
        assert_eq!(
            state.reply(
                query(identity(&child)?, Some(child_id), parent_owner),
                Witness::default()
            ),
            Reply::HookMembership { member: false }
        );
        assert_eq!(
            state.reply(
                query(identity(&child)?, None, parent_owner),
                Witness::default()
            ),
            Reply::HookMembership { member: false }
        );
        let aliases = [Incarnation::from_bytes([6; 16]), parent_owner];
        let alias_id = WorkbenchId::try_from(Incarnation::from_bytes([7; 16]))?;
        for process_owner in aliases {
            state.bind_job(
                RecordingTarget {
                    session,
                    child: Some(alias_id),
                    process_owner,
                },
                std::sync::Arc::downgrade(&coordinator),
            );
        }
        state.bind_job(
            RecordingTarget {
                session,
                child: Some(alias_id),
                process_owner: aliases[0],
            },
            std::sync::Arc::downgrade(&child_job),
        );
        assert!(!state.jobs.contains_key(&(session, Some(alias_id))));
        let target = RecordingTarget {
            session,
            child: Some(child_id),
            process_owner: child_owner,
        };
        assert!(state.close_child_job(target));
        state.bind_job(target, std::sync::Arc::downgrade(&child_job));
        assert_eq!(
            state.reply(
                query(identity(&child)?, Some(child_id), child_owner),
                Witness::default()
            ),
            Reply::HookMembership { member: false }
        );
        drop(child.stdin.take());
        assert!(child.wait()?.success());
        assert_eq!(
            state.reply(
                query(identity(&parent)?, None, parent_owner),
                Witness::default()
            ),
            Reply::HookMembership { member: true }
        );
        drop(parent.stdin.take());
        assert!(parent.wait()?.success());
        Ok(())
    }
}

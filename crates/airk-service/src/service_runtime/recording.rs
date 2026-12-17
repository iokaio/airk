// SPDX-License-Identifier: Apache-2.0
//! Native service endpoint for live recording. No generic control method routes here.
use super::{
    State,
    browser_workbench::{RecordingHelper, Scope as BrowserScope},
    unix_ms,
    workbench_reads::whole_membership_roots,
};
use crate::workbench_records::{
    binding::{
        HookParticipant, QualifiedReceipt, RecordingSelection, Registry, TurnBinding, TurnHandle,
        WriteRoot,
    },
    recording_admission::{Admission, Issuer, LiveGrant, ProcessIdentity, WindowAuthorization},
};
use airk_core::{
    agent_assist::hook::HookClient,
    catalog_management::{
        CatalogDetail, CatalogEntity, CatalogItem, CatalogKind, CatalogPage, CatalogPageRequest,
    },
    combined_reads::ResolvedSelection,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, MAX_SELECTION, QueryProjectId, SourceRootId},
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::WindowScopeSelection,
    workbench_records::{Client, WorkbenchId},
};
use airk_ipc::{
    endpoint::{self, Listener, NativePeer, Stream},
    install_reader::{self, Discovery},
    workbench_recording::{
        self as wire, Channel, Code, FileTime, Frame, Opening, Reply, ReplyFrame, Request, Witness,
    },
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot},
    task::{JoinHandle, JoinSet},
};

#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, OwnedHandle};
#[cfg(windows)]
type Launcher = OwnedHandle;
#[cfg(target_os = "macos")]
type Launcher = NativePeer;
#[cfg(target_os = "linux")]
type Launcher = Arc<NativePeer>;

mod cases;
mod children;
mod evidence;
mod hook_policy;
mod workspace;

const FIRST: Duration = Duration::from_secs(2);
// Recording is optional and must leave time for Send under the 1C claim.
const BROWSER_RECORDING_BUDGET: Duration = Duration::from_secs(2);
type HostRequest = (Request, Witness, oneshot::Sender<bool>);

pub(super) struct Recording {
    image: PathBuf,
    adapter_sha256: airk_core::identity::Sha256Digest,
    state: Weak<State>,
    admission: Mutex<Admission>,
    hosts: Mutex<BTreeMap<Incarnation, mpsc::Sender<HostRequest>>>,
    turns: Mutex<BTreeMap<WorkbenchId, BoundTurn>>,
    registry: Registry,
}

#[derive(Clone)]
struct BoundTurn {
    connection: Incarnation,
    handle: TurnHandle,
    process_owner: Incarnation,
    conversation: WorkbenchId,
    click: WorkbenchId,
    client: Client,
    participant: Option<HookParticipant>,
    vendor_bound: bool,
    vendor_turn: Option<String>,
    child_policy: Option<airk_core::agent_assist::settings::WorkbenchChildPolicy>,
    children: BTreeMap<WorkbenchId, children::BoundChild>,
    evidence: Arc<evidence::Grant>,
    recording_index: IndexId,
}

impl BoundTurn {
    fn admits_activity(&self, connection: Incarnation, binding: wire::HostActivityBinding) -> bool {
        self.connection == connection
            && self.handle.session() == binding.session_id
            && self.process_owner == binding.process_owner_id
            && self.conversation == binding.conversation_id
            && self.click == binding.click_id
    }
}

pub(super) struct ListenerTask(JoinHandle<()>);

impl Drop for ListenerTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Recording {
    pub fn start(state: &Arc<State>) -> Result<ListenerTask> {
        #[cfg(target_os = "linux")]
        airk_process::unix_peer::require_socket_peer_proof()?;
        let pointer = airk_process::user_folders::install_pointer()?;
        let Discovery::Verified(installation) =
            install_reader::read(&pointer, |signing, images| {
                #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                if let Some(root) = airk_process::user_folders::i4_fixture_root() {
                    // The canonical reader still hashes both exact fixture images.
                    return super::i4_fixture::verify_images(root, signing, images)
                        .map_err(|error| ("installation_unverified".into(), error.to_string()));
                }
                use airk_core::install_record::Signing;
                use airk_process::signature::Claim;
                let claim = match signing {
                    Signing::Windows {
                        publisher,
                        identity_eku,
                    } => Claim::Windows {
                        publisher,
                        identity_eku,
                    },
                    Signing::Macos { team_id } => Claim::Macos { team_id },
                    Signing::Linux { signed, integrity } => Claim::Linux {
                        signed: *signed,
                        integrity,
                    },
                };
                airk_process::signature::verify(claim, images)
                    .map(|_| ())
                    .map_err(|error| (error.code.into(), error.message))
            })
        else {
            anyhow::bail!("recording installation unavailable");
        };
        ensure!(
            std::env::current_exe()?.canonicalize()? == installation.airk.canonicalize()?
                && Path::new(&installation.record.locations.state).canonicalize()?
                    == state.control_root
                && installation.record.executables.airk.sha256.to_string()
                    == state.executable_sha256,
            "recording installation changed"
        );
        let address = endpoint::endpoint(&state.control_root, wire::ROLE)?;
        let mut listener = Listener::bind(&address)?;
        let owner = Arc::new(Self {
            image: installation.airkctl.canonicalize()?,
            adapter_sha256: installation.record.executables.airkctl.sha256,
            state: Arc::downgrade(state),
            admission: Mutex::new(Admission::new()),
            hosts: Mutex::new(BTreeMap::new()),
            turns: Mutex::new(BTreeMap::new()),
            registry: Registry::new(state.instance, &state.control_root)?,
        });
        state
            .recording
            .set(owner.clone())
            .ok()
            .ok_or_else(|| anyhow::anyhow!("recording already initialized"))?;
        Ok(ListenerTask(tokio::spawn(async move {
            let mut peers = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept_attested() => match accepted {
                        Ok((stream, peer)) => {
                            if peers.len() < 128 {
                                peers.spawn(owner.clone().serve(stream, Arc::new(peer)));
                            }
                        }
                        Err(error) if error.is::<endpoint::PeerRejected>() => {}
                        Err(_) => break,
                    },
                    _ = peers.join_next(), if !peers.is_empty() => {}
                }
            }
        })))
    }

    pub(super) async fn qualified(&self, peer: &NativePeer) -> bool {
        use sha2::{Digest, Sha256};

        if !endpoint::peer_image_is_current(peer) {
            return false;
        }
        let candidate = peer.image_path().to_owned();
        let image = self.image.clone();
        let expected = self.adapter_sha256;
        tokio::task::spawn_blocking(move || {
            if !candidate.canonicalize().is_ok_and(|path| path == image) {
                return false;
            }
            let Ok(mut file) = std::fs::File::open(image) else {
                return false;
            };
            let mut digest = Sha256::new();
            std::io::copy(&mut file, &mut digest).is_ok()
                && expected.as_bytes() == digest.finalize().as_slice()
        })
        .await
        .is_ok_and(|valid| valid)
            && endpoint::peer_image_is_current(peer)
    }

    async fn serve(self: Arc<Self>, stream: Stream, peer: Arc<NativePeer>) -> Result<()> {
        let mut channel = Channel::new(stream);
        let Some((first, witness)) = tokio::time::timeout(FIRST, channel.first()).await?? else {
            return Ok(());
        };
        let id = match &first {
            Opening::Request(frame) => frame.id,
            Opening::Unsupported(id) => *id,
        };
        if !self.qualified(&peer).await {
            channel
                .write(&ReplyFrame::new(id, Code::RecordingImageUnsupported.into()))
                .await?;
            return Ok(());
        }
        let Opening::Request(first) = first else {
            channel
                .write(&ReplyFrame::new(
                    id,
                    Code::RecordingProtocolUnsupported.into(),
                ))
                .await?;
            return Ok(());
        };
        let state = self
            .state
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("recording service closed"))?;
        let instance = state.instance;
        if !matches!(first.request, Request::Open { .. }) {
            witness.check_empty()?;
        }
        match first.request {
            Request::Open {
                expected_instance,
                owner_generation,
                launcher_pid,
                launcher_creation_filetime,
            } if expected_instance == instance => {
                let (launcher_handle, launcher) =
                    match open_launcher(&peer, launcher_pid, launcher_creation_filetime, witness) {
                        Ok(launcher) => launcher,
                        Err(code) => {
                            channel
                                .write(&ReplyFrame::new(first.id, code.into()))
                                .await?;
                            return Ok(());
                        }
                    };
                drop(state);
                self.open_host(
                    channel,
                    first.id,
                    owner_generation,
                    peer,
                    Issuer::Window(launcher),
                    HostWitness::Window(launcher_handle),
                )
                .await?;
            }
            Request::OpenBrowserHelper {
                expected_instance,
                owner_generation,
            } if expected_instance == instance => {
                let Some(registration) = state
                    .browser_workbench
                    .recording_helper(owner_generation, &peer)
                else {
                    channel
                        .write(&ReplyFrame::new(
                            first.id,
                            Code::RecordingPeerUnverified.into(),
                        ))
                        .await?;
                    return Ok(());
                };
                drop(state);
                let issuer = Issuer::Browser(ProcessIdentity::from_peer(&peer));
                self.open_host(
                    channel,
                    first.id,
                    owner_generation,
                    peer,
                    issuer,
                    HostWitness::Browser(registration),
                )
                .await?;
            }
            Request::WorkbenchRecordingAuthorize {
                expected_instance,
                window_id,
                lease,
                owner_generation,
                authorization,
            } if expected_instance == instance => {
                let response = self
                    .authorize(peer, owner_generation, window_id, lease, authorization)
                    .await;
                channel
                    .write(&ReplyFrame::new(
                        first.id,
                        response.unwrap_or_else(Reply::from),
                    ))
                    .await?;
            }
            Request::BeginCaseWitness {
                expected_instance,
                owner_generation,
                window_id,
                lease,
                declaration,
            } if expected_instance == instance && owner_generation.as_bytes() != &[0; 16] => {
                let request = cases::Begin {
                    window_id,
                    lease,
                    declaration: *declaration,
                };
                self.case_witness(channel, first.id, peer, request).await?;
            }
            _ => {
                channel
                    .write(&ReplyFrame::new(
                        first.id,
                        Code::RecordingPeerUnverified.into(),
                    ))
                    .await?
            }
        }
        Ok(())
    }

    async fn open_host(
        self: &Arc<Self>,
        mut channel: Channel,
        request_id: Incarnation,
        generation: Incarnation,
        peer: Arc<NativePeer>,
        issuer: Issuer,
        witness: HostWitness,
    ) -> Result<()> {
        if !witness.live() {
            channel
                .write(&ReplyFrame::new(
                    request_id,
                    Code::RecordingPeerUnverified.into(),
                ))
                .await?;
            return Ok(());
        }
        let connection = fresh()?;
        let (send, receive) = mpsc::channel(1);
        let opened = self
            .admission
            .lock()
            .map_err(|_| anyhow::anyhow!("recording admission closed"))?
            .open(generation, connection, issuer);
        if let Err(code) = opened {
            channel
                .write(&ReplyFrame::new(request_id, code.into()))
                .await?;
            return Ok(());
        }
        let guard = LiveConnection {
            registered: Mutex::new(BTreeMap::new()),
            owner: self.clone(),
            generation,
            connection,
            witness,
        };
        self.hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("recording hosts closed"))?
            .insert(connection, send);
        channel
            .write(&ReplyFrame::new(request_id, Reply::Opened {}))
            .await?;
        guard.run(channel, receive, peer).await
    }

    async fn authorize(
        self: &Arc<Self>,
        peer: Arc<NativePeer>,
        owner: Incarnation,
        window_id: Incarnation,
        lease: airk_core::service::WindowLease,
        authorization: wire::Authorization,
    ) -> Result<Reply, Code> {
        let id = fresh().map_err(|_| Code::RecordingCapacity)?;
        let issuer = ProcessIdentity::from_peer(&peer);
        let worker = self.clone();
        let (connection, claim) = tokio::task::spawn_blocking(move || {
            let now = Instant::now();
            worker
                .admission
                .lock()
                .map_err(|_| Code::RecordingCapacity)?
                .authorize(
                    owner,
                    issuer,
                    window_id,
                    &lease,
                    authorization,
                    id,
                    now,
                    |request| worker.grant(request, peer, now + wire::CHALLENGE_TIMEOUT),
                )
        })
        .await
        .map_err(|_| Code::RecordingCapacity)??;
        self.deliver_challenge(connection, id, claim, None).await
    }

    pub(super) async fn authorize_browser(
        self: &Arc<Self>,
        helper: RecordingHelper,
        scope: Arc<BrowserScope>,
        selection: WindowScopeSelection,
        authorization: wire::Authorization,
    ) -> Result<Reply, Code> {
        let wire::Authorization::Prepared { read_scope_id, .. } = authorization else {
            return Err(Code::RecordingBindingMismatch);
        };
        let id = fresh().map_err(|_| Code::RecordingCapacity)?;
        let generation = helper.generation;
        let issuer = ProcessIdentity::from_peer(&helper.peer);
        let deadline = Instant::now() + BROWSER_RECORDING_BUDGET;
        let worker = self.clone();
        // Resolve the retained roots away from the admission mutex. If the
        // lookup times out, there is no recording reservation to settle.
        let grant = tokio::time::timeout_at(
            deadline.into(),
            tokio::task::spawn_blocking(move || {
                worker.browser_grant(helper, scope, &selection, read_scope_id, deadline)
            }),
        )
        .await
        .map_err(|_| Code::RecordingChallengeExpired)?
        .map_err(|_| Code::RecordingCapacity)??;
        let now = Instant::now();
        if now >= deadline {
            return Err(Code::RecordingChallengeExpired);
        }
        let (connection, claim) = self
            .admission
            .try_lock()
            .map_err(|_| Code::RecordingCapacity)?
            .authorize_browser(generation, issuer, authorization, id, now, |_| Ok(grant))?;
        self.deliver_challenge(connection, id, claim, Some(deadline))
            .await
    }

    async fn deliver_challenge(
        self: &Arc<Self>,
        connection: Incarnation,
        id: Incarnation,
        claim: wire::Claim,
        deadline: Option<Instant>,
    ) -> Result<Reply, Code> {
        let wait = deadline.map_or(wire::HOOK_TIMEOUT, |until| {
            until
                .saturating_duration_since(Instant::now())
                .min(wire::HOOK_TIMEOUT)
        });
        let accepted = !wait.is_zero()
            && self
                .ask_host(
                    connection,
                    Request::TurnChallenge {
                        challenge_id: id,
                        claim_id: claim.claim_id,
                        conversation_id: claim.conversation_id,
                        click_id: claim.click_id,
                    },
                    Witness::default(),
                    wait,
                )
                .await;
        if let Some(deadline) = deadline {
            let owner = self.clone();
            let settle = tokio::task::spawn_blocking(move || {
                let mut admission = owner
                    .admission
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?;
                let now = Instant::now();
                admission.settle_delivery(id, accepted && now < deadline, now)
            });
            tokio::time::timeout_at(deadline.into(), settle)
                .await
                .map_err(|_| Code::RecordingChallengeExpired)?
                .map_err(|_| Code::RecordingCapacity)??;
        } else {
            self.admission
                .lock()
                .map_err(|_| Code::RecordingCapacity)?
                .settle_delivery(id, accepted, Instant::now())?;
        }
        Ok(Reply::Authorized {})
    }

    fn grant(
        &self,
        request: WindowAuthorization<'_>,
        issuer: Arc<NativePeer>,
        deadline: Instant,
    ) -> Result<LiveGrant, Code> {
        let stale = Code::RecordingScopeStale;
        let state = self.state.upgrade().ok_or(stale)?;
        let grant = state
            .windows
            .lock()
            .map_err(|_| stale)?
            .recording_scope(request.window_id, request.lease, &issuer)
            .ok_or(stale)?;
        if grant.scope_identity != request.claim.read_scope_id {
            return Err(stale);
        }
        let gate = state.catalog_gate.clone().ok_or(stale)?;
        let ticket = gate
            .begin_issue(grant.selection.namespace, grant.catalog_revision)
            .map_err(|_| stale)?;
        let members = read_recording_members(
            &state.control_root,
            &grant.selection,
            grant.catalog_revision,
            deadline,
        )?;
        let state = self.state.clone();
        let lease = request.lease.clone();
        let window = request.window_id;
        Ok(LiveGrant {
            members,
            window_selection: grant.selection.clone(),
            selection: RecordingSelection {
                gate,
                ticket,
                reference: grant.selection_ref,
            },
            owner_live: Box::new(move || {
                issuer.is_live()
                    && state.upgrade().is_some_and(|state| {
                        !state.draining.load(std::sync::atomic::Ordering::Acquire)
                            && state.windows.lock().is_ok_and(|windows| {
                                windows
                                    .recording_scope(window, &lease, &issuer)
                                    .is_some_and(|current| {
                                        current.selection_ref == grant.selection_ref
                                    })
                            })
                    })
            }),
        })
    }

    fn browser_grant(
        &self,
        helper: RecordingHelper,
        scope: Arc<BrowserScope>,
        selection: &WindowScopeSelection,
        read_scope: Sha256Digest,
        deadline: Instant,
    ) -> Result<LiveGrant, Code> {
        use std::sync::atomic::Ordering;

        let stale = Code::RecordingScopeStale;
        let state = self.state.upgrade().ok_or(stale)?;
        check_browser_recording_scope(
            state.instance,
            helper.project,
            &scope.reference,
            &scope.resolved,
            selection,
            read_scope,
        )?;
        if !helper.live() || state.draining.load(Ordering::Acquire) || !scope.recording_live() {
            return Err(stale);
        }
        let members = read_recording_members(
            &state.control_root,
            selection,
            scope.reference.catalog_revision,
            deadline,
        )?;
        let state = self.state.clone();
        Ok(LiveGrant {
            members,
            window_selection: selection.clone(),
            selection: scope.recording_selection(),
            owner_live: Box::new(move || {
                helper.live()
                    && state.upgrade().is_some_and(|state| {
                        !state.draining.load(Ordering::Acquire)
                            && state.instance == scope.reference.service_instance
                    })
            }),
        })
    }

    async fn ask_host(
        &self,
        connection: Incarnation,
        request: Request,
        witness: Witness,
        deadline: Duration,
    ) -> bool {
        let sender = self
            .hosts
            .lock()
            .ok()
            .and_then(|hosts| hosts.get(&connection).cloned());
        let Some(sender) = sender else {
            return false;
        };
        let (send, receive) = oneshot::channel();
        sender.try_send((request, witness, send)).is_ok()
            && tokio::time::timeout(deadline, receive)
                .await
                .is_ok_and(|reply| matches!(reply, Ok(true)))
    }

    pub async fn hook(&self, peer: &NativePeer, receipt: &QualifiedReceipt<'_>, deadline: Instant) {
        if !self.qualified(peer).await {
            return;
        }
        let Some(receipt) = receipt.for_recording() else {
            return;
        };
        let event = receipt.event();
        let target = self.turns.lock().ok().and_then(|turns| {
            let mut matches = turns.values().flat_map(|turn| {
                turn.participants()
                    .filter(|(_, part)| {
                        part.client == event.client
                            && part.vendor_session == event.session
                            && part.vendor_child == event.agent
                    })
                    .map(|(owner, part)| (turn.handle, turn.connection, owner, part))
            });
            let (handle, connection, owner, participant) = matches.next()?;
            matches
                .next()
                .is_none()
                .then(|| (handle, connection, owner, participant.clone()))
        });
        let Some((handle, connection, process_owner, participant)) = target else {
            return;
        };
        if !self.registry.is_live(handle) {
            return;
        }
        let Ok(membership_id) = fresh() else {
            return;
        };
        #[cfg(target_os = "linux")]
        let (creation, witness) = {
            let Ok(witness) = Witness::from_peer(peer) else {
                return;
            };
            (FileTime::LINUX_PIDFD, witness)
        };
        #[cfg(not(target_os = "linux"))]
        let (creation, witness) = (FileTime(endpoint::peer_birth(peer)), Witness::default());
        let permitted = || {
            self.state
                .upgrade()
                .is_some_and(|state| hook_policy::enabled(&state.control_root, &receipt))
                && Instant::now() < deadline
        };
        let membership = async {
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .min(wire::HOOK_TIMEOUT);
            !remaining.is_zero()
                && self
                    .ask_host(
                        connection,
                        Request::CheckHookMembership {
                            membership_id,
                            session_id: handle.session(),
                            process_owner_id: process_owner,
                            child_id: participant.child,
                            hook_pid: peer.pid(),
                            hook_creation_filetime: creation,
                        },
                        witness,
                        remaining,
                    )
                    .await
        };
        if hook_policy::check_membership(permitted, membership).await
            && endpoint::peer_image_is_current(peer)
            && Instant::now() < deadline
        {
            let _ =
                self.registry
                    .append_hook_receipt(handle, &participant, &receipt, unix_ms(), None);
        }
    }
}

#[cfg(windows)]
fn open_launcher(
    _: &NativePeer,
    pid: u32,
    creation: FileTime,
    witness: Witness,
) -> Result<(Launcher, ProcessIdentity), Code> {
    witness
        .check_empty()
        .map_err(|_| Code::RecordingPeerUnverified)?;
    let handle = endpoint::open_verified_process(pid, creation.0)
        .map_err(|_| Code::RecordingPeerUnverified)?;
    Ok((handle, ProcessIdentity { pid, creation }))
}

#[cfg(target_os = "macos")]
fn open_launcher(
    host: &NativePeer,
    pid: u32,
    creation: FileTime,
    witness: Witness,
) -> Result<(Launcher, ProcessIdentity), Code> {
    witness
        .check_empty()
        .map_err(|_| Code::RecordingPeerUnverified)?;
    let peer = NativePeer::open(pid).map_err(|_| Code::RecordingPeerUnverified)?;
    if peer.birth() != creation.0 || host.parent_pid() != Some(peer.pid()) || !peer.is_live() {
        return Err(Code::RecordingPeerUnverified);
    }
    Ok((peer, ProcessIdentity { pid, creation }))
}

#[cfg(target_os = "linux")]
fn open_launcher(
    host: &NativePeer,
    pid: u32,
    creation: FileTime,
    witness: Witness,
) -> Result<(Launcher, ProcessIdentity), Code> {
    if creation != FileTime::LINUX_PIDFD {
        return Err(Code::RecordingPeerUnverified);
    }
    let peer = Arc::new(witness.into_peer(pid).map_err(witness_refusal)?);
    if !peer.image_is_current()
        || host.parent_pid() != Some(peer.pid())
        || !peer.is_live()
        || !host.is_live()
    {
        return Err(Code::RecordingPeerUnverified);
    }
    let identity = ProcessIdentity::from_peer(&peer);
    Ok((peer, identity))
}

#[cfg(target_os = "linux")]
fn witness_refusal(error: anyhow::Error) -> Code {
    if error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>() {
        Code::RecordingPeerProofUnavailable
    } else {
        Code::RecordingPeerUnverified
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn pid_reuse_recording_launcher_refuses_missing_and_exited_custody() -> Result<()> {
    use std::{
        os::fd::{FromRawFd, OwnedFd},
        process::{Command, Stdio},
    };
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let host = NativePeer::from_child(&mut child)?;
    let pid = host.pid();
    let relayed = Witness::from_peer(&host)?;
    let parent = std::process::id();
    // SAFETY: this fixture opens its own process, which cannot exit or recycle here.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, parent, 0) };
    ensure!(fd >= 0, "could not retain the test launcher pidfd");
    // SAFETY: pidfd_open returned a fresh owned descriptor.
    let launcher =
        NativePeer::from_relayed_pidfd(parent, unsafe { OwnedFd::from_raw_fd(fd as i32) })?;
    let (accepted, _) = open_launcher(
        &host,
        parent,
        FileTime::LINUX_PIDFD,
        Witness::from_peer(&launcher)?,
    )
    .map_err(|code| anyhow::anyhow!("{code:?}"))?;
    assert!(endpoint::same_live_peer(&launcher, &accepted));
    assert!(matches!(
        open_launcher(&host, pid, FileTime::LINUX_PIDFD, Witness::default()),
        Err(Code::RecordingPeerProofUnavailable)
    ));
    drop(child.stdin.take());
    assert!(child.wait()?.success());
    assert!(matches!(
        open_launcher(&host, pid, FileTime::LINUX_PIDFD, relayed),
        Err(Code::RecordingPeerUnverified)
    ));
    Ok(())
}

#[cfg(windows)]
fn launcher_live(handle: &Launcher) -> bool {
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};
    // SAFETY: this connection retains the open launcher process object.
    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn launcher_live(handle: &Launcher) -> bool {
    handle.image_is_current()
}

enum HostWitness {
    Window(Launcher),
    Browser(RecordingHelper),
}

impl HostWitness {
    fn live(&self) -> bool {
        match self {
            Self::Window(handle) => launcher_live(handle),
            Self::Browser(registration) => registration.live(),
        }
    }

    async fn browser_closed(&self) {
        match self {
            Self::Window(_) => std::future::pending().await,
            Self::Browser(registration) => registration.closed.cancelled().await,
        }
    }
}

struct LiveConnection {
    registered: Mutex<BTreeMap<(WorkbenchId, WorkbenchId, Incarnation), TurnHandle>>,
    owner: Arc<Recording>,
    generation: Incarnation,
    connection: Incarnation,
    witness: HostWitness,
}

impl LiveConnection {
    async fn run(
        &self,
        mut channel: Channel,
        mut incoming: mpsc::Receiver<HostRequest>,
        peer: Arc<NativePeer>,
    ) -> Result<()> {
        loop {
            tokio::select! {
                _ = self.witness.browser_closed() => break,
                frame = channel.next() => match frame? {
                    Some(Frame::Request(frame)) => {
                        let reply = match frame.request {
                            Request::TurnEvidence { binding, request } => self.evidence(&peer, binding, request).await,
                            Request::WorkspaceBaseline { binding } => self.workspace_baseline(&peer, binding).await,
                            Request::ReportHostActivity { binding, observation }
                                if matches!(observation.activity, wire::HostActivity::TreeDrained { .. }) =>
                            {
                                self.workspace_settle(&peer, binding, observation).await
                            }
                            request => self.request(request, &peer).unwrap_or_else(Reply::from),
                        };
                        channel.write(&ReplyFrame::new(frame.id, reply)).await?;
                    }
                    Some(Frame::Reply(_)) => anyhow::bail!("unexpected recording reply"),
                    None => break,
                },
                call = incoming.recv() => {
                    let Some((request, witness, sender)) = call else { break; };
                    let challenge = matches!(request, Request::TurnChallenge { .. });
                    if sender.is_closed() { continue; }
                    let reply = channel.exchange_with_witness(
                        fresh()?, request, witness, wire::HOOK_TIMEOUT, |request, witness| {
                            witness.check_empty()?;
                            Ok(self.request(request, &peer).unwrap_or_else(Reply::from))
                        }
                    ).await?;
                    let accepted = if challenge {
                        matches!(reply, Reply::ChallengeReceived {})
                    } else {
                        matches!(reply, Reply::HookMembership { member: true })
                    };
                    let _ = sender.send(accepted);
                }
            }
        }
        Ok(())
    }

    fn request(&self, request: Request, peer: &Arc<NativePeer>) -> Result<Reply, Code> {
        let mismatch = Code::RecordingBindingMismatch;
        if !peer.is_live() || !self.witness.live() {
            return Err(Code::RecordingPeerUnverified);
        }
        match request {
            Request::StagePrepared { claim } => {
                self.owner
                    .admission
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?
                    .stage(self.generation, self.connection, claim)?;
                Ok(Reply::PreparedStaged {})
            }
            Request::RegisterTurn {
                challenge_id,
                process_owner_id,
                claim,
                admitted,
            } => {
                let grant = self
                    .owner
                    .admission
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?
                    .consume(
                        self.generation,
                        self.connection,
                        challenge_id,
                        claim,
                        Instant::now(),
                    )?;
                if matches!(self.witness, HostWitness::Browser(_)) && admitted.capture_child_policy
                {
                    return Err(mismatch);
                }
                let state = self
                    .owner
                    .state
                    .upgrade()
                    .ok_or(Code::RecordingPeerUnverified)?;
                let child_policy = children::capture_policy(admitted.capture_child_policy)?;
                let cwd = PathBuf::from(admitted.working_directory);
                if !cwd.is_absolute() || cwd.canonicalize().ok().as_ref() != Some(&cwd) {
                    return Err(mismatch);
                }
                let (index, write_folder_outside_project, write_root) =
                    recording_owner(&grant.members, &cwd, admitted.read_only_turn)?;
                let evidence = Arc::new(evidence::Grant::new(
                    grant.window_selection,
                    grant.selection.clone(),
                ));
                let mut roots_by_index: BTreeMap<_, BTreeSet<_>> = grant
                    .members
                    .into_iter()
                    .map(|(index, roots)| (index, roots.into_keys().collect()))
                    .collect();
                let roots = roots_by_index.remove(&index).ok_or(mismatch)?;
                let weak_owner = Arc::downgrade(&self.owner);
                let process = Arc::clone(peer);
                let connection = self.connection;
                let handle = self
                    .owner
                    .registry
                    .register(
                        TurnBinding {
                            service_instance: state.instance,
                            owner: self.generation,
                            conversation: claim.conversation_id,
                            click: claim.click_id,
                            process_owner: process_owner_id,
                            scope: claim.read_scope_id,
                            index,
                            roots,
                            other_indexes: roots_by_index,
                            write_folder_outside_project,
                            write_root,
                            cwd,
                            client: admitted.client,
                            expected_vendor_session: admitted.expected_vendor_session_id,
                        },
                        grant.selection,
                        move || {
                            process.is_live()
                                && (grant.owner_live)()
                                && weak_owner.upgrade().is_some_and(|owner| {
                                    owner
                                        .hosts
                                        .lock()
                                        .is_ok_and(|hosts| hosts.contains_key(&connection))
                                })
                        },
                    )
                    .map_err(|_| mismatch)?;
                self.owner
                    .turns
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?
                    .insert(
                        handle.session(),
                        BoundTurn {
                            connection,
                            handle,
                            process_owner: process_owner_id,
                            conversation: claim.conversation_id,
                            click: claim.click_id,
                            client: admitted.client,
                            participant: None,
                            vendor_bound: false,
                            vendor_turn: None,
                            child_policy: child_policy.clone(),
                            children: BTreeMap::new(),
                            evidence,
                            recording_index: index,
                        },
                    );
                self.registered
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?
                    .insert(
                        (claim.conversation_id, claim.click_id, process_owner_id),
                        handle,
                    );
                Ok(Reply::TurnRegistered {
                    session_id: handle.session(),
                    recording_index: None,
                    write_folder_outside_project: false,
                    child_policy,
                })
            }
            Request::ReadTurn {
                conversation_id,
                click_id,
                process_owner_id,
            } => {
                let handle = self
                    .registered
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?
                    .get(&(conversation_id, click_id, process_owner_id))
                    .copied()
                    .ok_or(Code::RecordingChallengeStale)?;
                let address = self
                    .owner
                    .registry
                    .recording_address(handle)
                    .map_err(|_| mismatch)?;
                let turns = self
                    .owner
                    .turns
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?;
                let active = turns.get(&handle.session());
                if active.is_none() && address.is_none() {
                    return Err(Code::RecordingScopeStale);
                }
                // The authenticated host can still recover its original active
                // registration when capture is off. Only an eligible address
                // supplies an index for publication on the public turn read.
                Ok(Reply::TurnRegistered {
                    session_id: handle.session(),
                    recording_index: address.as_ref().map(|bound| bound.index_id),
                    write_folder_outside_project: address
                        .is_some_and(|bound| bound.write_folder_outside_project),
                    child_policy: active.and_then(|turn| turn.child_policy.clone()),
                })
            }
            Request::BindParticipant {
                session_id,
                child_id: None,
                client,
                vendor_session_id,
                vendor_turn_id,
                vendor_child_id: None,
            } => {
                let mut turns = self
                    .owner
                    .turns
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?;
                let turn = turns
                    .get_mut(&session_id)
                    .filter(|turn| turn.connection == self.connection && turn.client == client)
                    .ok_or(mismatch)?;
                if vendor_turn_id
                    .as_deref()
                    .is_some_and(|id| !crate::workbench_records::binding::valid_vendor_id(id))
                    || turn
                        .vendor_turn
                        .as_ref()
                        .zip(vendor_turn_id.as_ref())
                        .is_some_and(|(a, b)| a != b)
                {
                    return Err(mismatch);
                }
                self.owner
                    .registry
                    .bind_vendor(turn.handle, &vendor_session_id)
                    .map_err(|_| mismatch)?;
                if vendor_turn_id.is_some() {
                    turn.vendor_turn = vendor_turn_id;
                }
                turn.vendor_bound = true;
                turn.participant = hook_client(client).map(|client| HookParticipant {
                    child: None,
                    client,
                    vendor_session: vendor_session_id,
                    vendor_child: None,
                });
                Ok(Reply::ParticipantBound {})
            }
            Request::BindChildParticipant {
                session_id,
                child_id,
                process_owner_id,
                client,
                vendor_session_id,
            } => self.bind_child_participant(
                session_id,
                child_id,
                process_owner_id,
                client,
                vendor_session_id,
            ),
            Request::CloseChild {
                session_id,
                child_id,
                process_owner_id,
            } => self.close_child(session_id, child_id, process_owner_id),
            Request::CloseTurn { session_id } => {
                let mut turns = self
                    .owner
                    .turns
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?;
                let turn = turns
                    .get(&session_id)
                    .filter(|turn| turn.connection == self.connection)
                    .ok_or(mismatch)?;
                self.owner
                    .registry
                    .close(turn.handle)
                    .map_err(|_| mismatch)?;
                turns.remove(&session_id);
                Ok(Reply::TurnClosed {})
            }
            Request::ReportHostActivity {
                binding,
                observation,
            } => {
                let turn = self
                    .owner
                    .turns
                    .lock()
                    .map_err(|_| Code::RecordingCapacity)?
                    .get(&binding.session_id)
                    .filter(|turn| turn.admits_activity(self.connection, binding))
                    .cloned()
                    .ok_or(mismatch)?;
                let publication = turn.evidence.recording_publication(turn.recording_index);
                let capture = self
                    .owner
                    .registry
                    .append_process_activity(
                        turn.handle,
                        binding.process_owner_id,
                        observation,
                        publication,
                    )
                    .map_err(|_| mismatch)?;
                Ok(Reply::HostActivityAccepted { capture })
            }
            _ => Err(mismatch),
        }
    }
}

impl Drop for LiveConnection {
    fn drop(&mut self) {
        if let Ok(mut hosts) = self.owner.hosts.lock() {
            hosts.remove(&self.connection);
        }
        if let Ok(mut admission) = self.owner.admission.lock() {
            admission.close(self.generation, self.connection);
        }
        if let Ok(mut turns) = self.owner.turns.lock() {
            turns.retain(|_, turn| turn.connection != self.connection);
        }
        let _ = self.owner.registry.discard_owner(self.generation);
    }
}

fn fresh() -> Result<Incarnation> {
    use ring::rand::SecureRandom;
    let mut bytes = [0; 16];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("recording identity unavailable"))?;
    ensure!(bytes != [0; 16], "recording identity unavailable");
    Ok(Incarnation::from_bytes(bytes))
}

fn hook_client(client: Client) -> Option<HookClient> {
    match client {
        Client::ClaudeCode => Some(HookClient::ClaudeCode),
        Client::Codex => Some(HookClient::Codex),
        Client::Copilot => Some(HookClient::Copilot),
        Client::Grok | Client::Antigravity => None,
    }
}

fn check_browser_recording_scope(
    instance: Incarnation,
    project: airk_core::index_catalog::QueryProjectId,
    reference: &SelectionScopeRef,
    resolved: &ResolvedSelection,
    selection: &WindowScopeSelection,
    read_scope: Sha256Digest,
) -> Result<(), Code> {
    let stale = Code::RecordingScopeStale;
    let selected: BTreeSet<_> = selection.index_ids.iter().copied().collect();
    let resolved_indexes: BTreeSet<_> = resolved
        .members
        .iter()
        .map(|member| member.index_id)
        .collect();
    if reference.service_instance != instance
        || reference.owner != SelectionOwnerKind::Admin
        || reference.scope_identity != read_scope
        || reference.catalog_revision != selection.expected_catalog_revision
        || resolved.selection.owner != reference.owner
        || resolved.selection.scope_identity != reference.scope_identity
        || resolved.selection.catalog_revision != reference.catalog_revision
        || selection.project_ids != [project]
        || resolved.project_ids != [project]
        || selected.is_empty()
        || selected.len() != selection.index_ids.len()
        || selected.len() != resolved.members.len()
        || selected != resolved_indexes
    {
        return Err(stale);
    }
    Ok(())
}

type RecordingMember = (IndexId, BTreeMap<SourceRootId, PathBuf>);

fn recording_owner(
    members: &[RecordingMember],
    cwd: &Path,
    read_only: bool,
) -> Result<(IndexId, bool, Option<WriteRoot>), Code> {
    use airk_process::directory::OpenedDirectory;
    let first = members.first().ok_or(Code::RecordingScopeStale)?.0;
    if read_only {
        return Ok((first, false, None));
    }
    // Compare directory identities once per root. A missing root cannot
    // contain the live folder. An unreadable root gives no such proof.
    let mut identities = Vec::new();
    for (index, roots) in members {
        for (root_id, root) in roots {
            match OpenedDirectory::open(root).and_then(|dir| dir.identity()) {
                Ok(identity) => identities.push((*index, *root_id, identity)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(Code::RecordingScopeStale),
            }
        }
    }
    for directory in cwd.ancestors() {
        let identity = OpenedDirectory::open(directory)
            .and_then(|dir| dir.identity())
            .map_err(|_| Code::RecordingScopeStale)?;
        if let Some((index, root_id, _)) = identities
            .iter()
            .find(|(_, _, candidate)| *candidate == identity)
        {
            // Decision 88: the write folder relative to the matched root,
            // in the canonical working directory's own spelling.
            let write_root = cwd.strip_prefix(directory).ok().map(|relative| WriteRoot {
                source_root_id: *root_id,
                source_root: directory.to_path_buf(),
                write_folder: relative.to_path_buf(),
            });
            return Ok((*index, false, write_root));
        }
    }
    Ok((first, true, None))
}

fn ordered_recording_indexes(
    selection: &WindowScopeSelection,
    mut defaults: impl FnMut(QueryProjectId) -> Result<Vec<IndexId>>,
) -> Result<Vec<IndexId>> {
    let mut remaining: BTreeSet<_> = selection.index_ids.iter().copied().collect();
    ensure!(
        !remaining.is_empty() && remaining.len() == selection.index_ids.len(),
        "invalid recording index selection"
    );
    let mut order = Vec::new();
    for project in selection
        .project_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
    {
        for index in defaults(project)? {
            if remaining.remove(&index) {
                order.push(index);
            }
        }
    }
    order.extend(remaining);
    Ok(order)
}

fn read_recording_members(
    control_root: &Path,
    selection: &WindowScopeSelection,
    revision: CatalogRevision,
    deadline: Instant,
) -> Result<Vec<RecordingMember>, Code> {
    airk_store::service::registry::ServiceRegistry::with_saved_before(
        control_root,
        Some(deadline),
        None,
        |registry| {
            let order = ordered_recording_indexes(selection, |project| {
                let detail = registry
                    .catalog_detail(&CatalogEntity::Project { id: project }, Some(revision))?;
                ensure!(
                    detail.revision == revision && detail.namespace == selection.namespace,
                    "project revision changed"
                );
                let Some(CatalogItem::Project(record)) = detail.item else {
                    anyhow::bail!("recording project unavailable");
                };
                Ok(record.default_indexes)
            })?;
            order
                .into_iter()
                .map(|index| {
                    let page = registry.catalog_page(&CatalogPageRequest {
                        kind: CatalogKind::Sources,
                        index_id: Some(index),
                        project_id: None,
                        after: None,
                        expected_catalog_revision: Some(revision),
                        limit: MAX_SELECTION,
                        max_bytes: airk_core::catalog_management::MAX_PAGE_BYTES,
                    })?;
                    let roots = recording_roots(index, selection, revision, page, |entity| {
                        registry.catalog_detail(entity, Some(revision))
                    })?;
                    Ok((index, roots))
                })
                .collect::<Result<Vec<_>>>()
        },
    )
    .map_err(|_| Code::RecordingScopeStale)
}

fn recording_roots(
    index: IndexId,
    selection: &WindowScopeSelection,
    revision: CatalogRevision,
    page: CatalogPage,
    mut detail: impl FnMut(&CatalogEntity) -> Result<CatalogDetail>,
) -> Result<BTreeMap<SourceRootId, PathBuf>> {
    ensure!(
        page.namespace == selection.namespace
            && page.revision == revision
            && page.continuation.is_none(),
        "recording scope is incomplete"
    );
    let mut memberships = Vec::with_capacity(selection.project_ids.len());
    for project_id in &selection.project_ids {
        let entry = detail(&CatalogEntity::Membership {
            project_id: *project_id,
            index_id: index,
        })?;
        ensure!(
            entry.namespace == selection.namespace && entry.revision == revision,
            "recording membership revision changed"
        );
        match entry.item {
            Some(CatalogItem::Membership(member))
                if member.project_id == *project_id && member.index_id == index =>
            {
                memberships.push(member)
            }
            None => {}
            _ => anyhow::bail!("recording membership does not match its grant"),
        }
    }
    let whole = whole_membership_roots(index, &selection.project_ids, &memberships);
    // These roots prove the working folder and admit ordinary located
    // activity. The MCP route checks every path against membership atoms.
    Ok(page
        .items
        .into_iter()
        .filter_map(|item| match item {
            CatalogItem::Source(source)
                if source.enabled
                    && source.index_id == index
                    && (selection.project_ids.is_empty() || whole.contains(&source.id)) =>
            {
                Some((source.id, PathBuf::from(source.canonical_path)))
            }
            _ => None,
        })
        .collect())
}

#[cfg(test)]
mod tests;

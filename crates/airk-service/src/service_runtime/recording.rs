// SPDX-License-Identifier: Apache-2.0
//! Windows service endpoint for live recording. No generic control method routes here.
use super::{State, unix_ms, workbench_reads::whole_membership_roots};
use crate::workbench_records::{
    binding::{HookParticipant, QualifiedReceipt, Registry, TurnBinding, TurnHandle},
    recording_admission::{Admission, LiveGrant, ProcessIdentity, WindowAuthorization},
};
use airk_core::{
    agent_assist::hook::HookClient,
    catalog_management::{
        CatalogDetail, CatalogEntity, CatalogItem, CatalogKind, CatalogPage, CatalogPageRequest,
    },
    identity::Incarnation,
    index_catalog::{CatalogRevision, IndexId, MAX_SELECTION, SourceRootId},
    service::WindowScopeSelection,
    workbench_records::{Client, WorkbenchId},
};
use airk_ipc::{
    endpoint::{self, Listener, Stream, WindowsPipePeer},
    install_reader::{self, Discovery},
    workbench_recording::{
        self as wire, Channel, Code, FileTime, Frame, Opening, Reply, ReplyFrame, Request,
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

mod children;

const FIRST: Duration = Duration::from_secs(2);
type HostRequest = (Request, oneshot::Sender<bool>);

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
}

pub(super) struct ListenerTask(JoinHandle<()>);

impl Drop for ListenerTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Recording {
    pub fn start(state: &Arc<State>) -> Result<ListenerTask> {
        let pointer = airk_process::user_folders::install_pointer()?;
        let Discovery::Verified(installation) =
            install_reader::read(&pointer, |signing, images| {
                let airk_core::install_record::Signing::Windows {
                    publisher,
                    identity_eku,
                } = signing
                else {
                    return Err((
                        "installation_unverified".into(),
                        "Windows image required".into(),
                    ));
                };
                airk_process::signature::verify(
                    airk_process::signature::Claim::Windows {
                        publisher,
                        identity_eku,
                    },
                    images,
                )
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

    async fn qualified(&self, peer: &WindowsPipePeer) -> bool {
        use sha2::{Digest, Sha256};

        if !peer.is_live() {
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
            && peer.is_live()
    }

    async fn serve(self: Arc<Self>, stream: Stream, peer: Arc<WindowsPipePeer>) -> Result<()> {
        let mut channel = Channel::new(stream);
        let Some(first) = tokio::time::timeout(FIRST, channel.first()).await?? else {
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
        let instance = self
            .state
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("recording service closed"))?
            .instance;
        match first.request {
            Request::Open {
                expected_instance,
                owner_generation,
                launcher_pid,
                launcher_creation_filetime,
            } if expected_instance == instance => {
                let connection = fresh()?;
                let launcher = ProcessIdentity {
                    pid: launcher_pid,
                    creation: launcher_creation_filetime,
                };
                let Ok(launcher_handle) =
                    endpoint::open_verified_process(launcher.pid, launcher.creation.0)
                else {
                    channel
                        .write(&ReplyFrame::new(
                            first.id,
                            Code::RecordingPeerUnverified.into(),
                        ))
                        .await?;
                    return Ok(());
                };
                let (send, receive) = mpsc::channel(1);
                let opened = self
                    .admission
                    .lock()
                    .map_err(|_| anyhow::anyhow!("recording admission closed"))?
                    .open(owner_generation, connection, launcher);
                if let Err(code) = opened {
                    channel
                        .write(&ReplyFrame::new(first.id, code.into()))
                        .await?;
                    return Ok(());
                }
                let guard = LiveConnection {
                    owner: self.clone(),
                    generation: owner_generation,
                    connection,
                };
                self.hosts
                    .lock()
                    .map_err(|_| anyhow::anyhow!("recording hosts closed"))?
                    .insert(connection, send);
                channel
                    .write(&ReplyFrame::new(first.id, Reply::Opened {}))
                    .await?;
                guard.run(channel, receive, peer, launcher_handle).await?;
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

    async fn authorize(
        self: &Arc<Self>,
        peer: Arc<WindowsPipePeer>,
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
        let accepted = self
            .ask_host(
                connection,
                Request::TurnChallenge {
                    challenge_id: id,
                    claim_id: claim.claim_id,
                    conversation_id: claim.conversation_id,
                    click_id: claim.click_id,
                },
                wire::HOOK_TIMEOUT,
            )
            .await;
        self.admission
            .lock()
            .map_err(|_| Code::RecordingCapacity)?
            .settle_delivery(id, accepted, Instant::now())?;
        Ok(Reply::Authorized {})
    }

    fn grant(
        &self,
        request: WindowAuthorization<'_>,
        issuer: Arc<WindowsPipePeer>,
        deadline: Instant,
    ) -> Result<LiveGrant, Code> {
        let stale = Code::RecordingScopeStale;
        let state = self.state.upgrade().ok_or(stale)?;
        let grant = state
            .windows
            .lock()
            .map_err(|_| stale)?
            .recording_scope(request.window_id, request.lease, request.issuer)
            .ok_or(stale)?;
        if grant.scope_identity != request.claim.read_scope_id {
            return Err(stale);
        }
        let [index] = grant.selection.index_ids.as_slice() else {
            return Err(stale);
        };
        let index = *index;
        let gate = state.catalog_gate.clone().ok_or(stale)?;
        let ticket = gate
            .begin_issue(grant.selection.namespace, grant.catalog_revision)
            .map_err(|_| stale)?;
        let roots = airk_store::service::registry::ServiceRegistry::with_saved_before(
            &state.control_root,
            Some(deadline),
            None,
            |registry| {
                let page = registry.catalog_page(&CatalogPageRequest {
                    kind: CatalogKind::Sources,
                    index_id: Some(index),
                    project_id: None,
                    after: None,
                    expected_catalog_revision: Some(grant.catalog_revision),
                    limit: MAX_SELECTION,
                    max_bytes: airk_core::catalog_management::MAX_PAGE_BYTES,
                })?;
                recording_roots(
                    index,
                    &grant.selection,
                    grant.catalog_revision,
                    page,
                    |entity| registry.catalog_detail(entity, Some(grant.catalog_revision)),
                )
            },
        )
        .map_err(|_| stale)?;
        let state = self.state.clone();
        let lease = request.lease.clone();
        let window = request.window_id;
        let identity = request.issuer;
        Ok(LiveGrant {
            index,
            roots,
            live: Box::new(move || {
                issuer.is_live()
                    && state.upgrade().is_some_and(|state| {
                        !state.draining.load(std::sync::atomic::Ordering::Acquire)
                            && state.windows.lock().is_ok_and(|windows| {
                                windows
                                    .recording_scope(window, &lease, identity)
                                    .is_some_and(|current| {
                                        current.selection_ref == grant.selection_ref
                                    })
                            })
                            && gate
                                .with_live_selection(ticket, &grant.selection_ref, || ())
                                .is_ok()
                    })
            }),
        })
    }

    async fn ask_host(
        &self,
        connection: Incarnation,
        request: Request,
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
        sender.try_send((request, send)).is_ok()
            && tokio::time::timeout(deadline, receive)
                .await
                .is_ok_and(|reply| matches!(reply, Ok(true)))
    }

    pub async fn hook(
        &self,
        peer: &WindowsPipePeer,
        receipt: &QualifiedReceipt<'_>,
        deadline: Instant,
    ) {
        let event = receipt.event_for_recording();
        if !self.qualified(peer).await {
            return;
        }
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
        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .min(wire::HOOK_TIMEOUT);
        if remaining.is_zero() {
            return;
        }
        let member = self
            .ask_host(
                connection,
                Request::CheckHookMembership {
                    membership_id,
                    session_id: handle.session(),
                    process_owner_id: process_owner,
                    child_id: participant.child,
                    hook_pid: peer.pid(),
                    hook_creation_filetime: FileTime(peer.created_filetime()),
                },
                remaining,
            )
            .await;
        if member && peer.is_live() && Instant::now() < deadline {
            let _ =
                self.registry
                    .append_hook_receipt(handle, &participant, receipt, unix_ms(), None);
        }
    }
}

struct LiveConnection {
    owner: Arc<Recording>,
    generation: Incarnation,
    connection: Incarnation,
}

impl LiveConnection {
    async fn run(
        &self,
        mut channel: Channel,
        mut incoming: mpsc::Receiver<HostRequest>,
        peer: Arc<WindowsPipePeer>,
        launcher: std::os::windows::io::OwnedHandle,
    ) -> Result<()> {
        loop {
            tokio::select! {
                frame = channel.next() => match frame? {
                    Some(Frame::Request(frame)) => {
                        let reply = self.request(frame.request, &peer, &launcher).unwrap_or_else(Reply::from);
                        channel.write(&ReplyFrame::new(frame.id, reply)).await?;
                    }
                    Some(Frame::Reply(_)) => anyhow::bail!("unexpected recording reply"),
                    None => break,
                },
                call = incoming.recv() => {
                    let Some((request, sender)) = call else { break; };
                    let challenge = matches!(request, Request::TurnChallenge { .. });
                    if sender.is_closed() { continue; }
                    let reply = channel.exchange(fresh()?, request, wire::HOOK_TIMEOUT, |request| {
                        self.request(request, &peer, &launcher).unwrap_or_else(Reply::from)
                    }).await?;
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

    fn request(
        &self,
        request: Request,
        peer: &Arc<WindowsPipePeer>,
        launcher: &std::os::windows::io::OwnedHandle,
    ) -> Result<Reply, Code> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject,
        };
        let mismatch = Code::RecordingBindingMismatch;
        // SAFETY: the host and launcher process objects remain pinned by this connection.
        if !peer.is_live()
            || unsafe { WaitForSingleObject(launcher.as_raw_handle(), 0) } != WAIT_TIMEOUT
        {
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
                            index: grant.index,
                            roots: grant.roots,
                            cwd,
                            client: admitted.client,
                            expected_vendor_session: admitted.expected_vendor_session_id,
                        },
                        move || {
                            process.is_live()
                                && (grant.live)()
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
                        },
                    );
                Ok(Reply::TurnRegistered {
                    session_id: handle.session(),
                    child_policy,
                })
            }
            Request::ReadTurn {
                conversation_id,
                click_id,
                process_owner_id,
            } => self
                .owner
                .turns
                .lock()
                .map_err(|_| Code::RecordingCapacity)?
                .values()
                .find(|turn| {
                    turn.connection == self.connection
                        && turn.conversation == conversation_id
                        && turn.click == click_id
                        && turn.process_owner == process_owner_id
                })
                .map(|turn| Reply::TurnRegistered {
                    session_id: turn.handle.session(),
                    child_policy: turn.child_policy.clone(),
                })
                .ok_or(Code::RecordingChallengeStale),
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

fn recording_roots(
    index: IndexId,
    selection: &WindowScopeSelection,
    revision: CatalogRevision,
    page: CatalogPage,
    mut detail: impl FnMut(&CatalogEntity) -> Result<CatalogDetail>,
) -> Result<BTreeSet<SourceRootId>> {
    ensure!(
        !selection.project_ids.is_empty()
            && page.namespace == selection.namespace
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
    let roots: BTreeSet<_> = page
        .items
        .into_iter()
        .filter_map(|item| match item {
            CatalogItem::Source(source)
                if source.enabled && source.index_id == index && whole.contains(&source.id) =>
            {
                Some(source.id)
            }
            _ => None,
        })
        .collect();
    ensure!(
        !roots.is_empty(),
        "recording scope has no whole-root authority"
    );
    Ok(roots)
}

#[cfg(test)]
mod tests;

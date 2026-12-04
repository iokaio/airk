// SPDX-License-Identifier: Apache-2.0
//! Project-bound relay on the connection opened by a user-started helper.
use super::{State, local_ipc, new_instance_id, open_reads, scope_grant};
use airk_catalog_control::catalog_admission::{IssueTicket, NativeCatalogAdmission};
use airk_core::{
    agent_scope::CatalogListing,
    combined_reads::{QualifiedOrigin, ResolvedSelection},
    identity::Incarnation,
    index_catalog::{PathScope, QueryProjectId},
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::{ControlResponse, WindowScopeSelection},
    workbench_admission::{
        PUBLICATION_CHANGED, PUBLICATION_UNVERIFIED, WorkbenchAdmissionBinding,
        WorkbenchAdmissionControl, WorkbenchPublicationBinding,
    },
    workbench_owner::{
        WorkbenchOwnerKind, WorkbenchOwnerOutcome, WorkbenchOwnerOutputFrame,
        WorkbenchOwnerRequest, WorkbenchOwnerRequestFrame, WorkbenchPrepareTurn, WorkbenchSendTurn,
    },
    workbench_packet::{TurnOutcome, TurnRequest},
};
use airk_endpoint::admin_contract::local::workbench::{
    BrowserConfirmTurn, BrowserPermissionDecision, BrowserPermissionOutcome, BrowserPrepareTurn,
    BrowserPreview, BrowserPreviewBinding, BrowserPreviewOutcome, BrowserTurnAddress,
    BrowserTurnConfirmation, BrowserWorkbenchCall,
    feedback::{BrowserFeedbackRequest, BrowserFeedbackResult},
};
use airk_ipc::workbench::{
    HELPER_FRAME_DEADLINE, HELPER_REPLY_BYTES, HELPER_REQUEST_BYTES, read_helper_frame,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context as TaskContext, Poll},
};
use tokio::{
    io::AsyncWrite,
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

const MAX_HELPERS: usize = 8;
const MAX_CONVERSATIONS: usize = 32;
const NO_HELPER: &str = "workbench_helper_unavailable";
const SHIFTED: &str = "workbench_packet_binding_mismatch";
const PERMISSION_STALE: &str = "workbench_permission_stale";
const PERMISSION_CHOICE_REFUSED: &str = "workbench_permission_choice_refused";
const PERMISSION_RELAY_UNAVAILABLE: &str = "workbench_permission_relay_unavailable";
type Rejected = &'static str;

fn project_skill_result(outcome: WorkbenchOwnerOutcome) -> Result<Value, Rejected> {
    use airk_core::workbench_skills::SkillMutationResult;
    let result = match outcome {
        WorkbenchOwnerOutcome::SkillsReviewed { inventory } => {
            SkillMutationResult::Inventory(inventory)
        }
        WorkbenchOwnerOutcome::SkillRefused { skill_error } => {
            SkillMutationResult::Refused { skill_error }
        }
        _ => return Err("workbench_skill_profile_unavailable"),
    };
    serde_json::to_value(result).map_err(|_| "workbench_skill_profile_unavailable")
}
type TurnKey = (Incarnation, Incarnation);

#[derive(Default)]
pub(super) struct Registry {
    entries: Mutex<BTreeMap<QueryProjectId, Arc<Helper>>>,
    closed: CancellationToken,
}

impl Registry {
    pub(super) fn close(&self) {
        self.closed.cancel();
    }

    fn lookup(&self, project: QueryProjectId) -> Option<Arc<Helper>> {
        self.entries
            .lock()
            .ok()?
            .get(&project)
            .filter(|helper| helper.ready.load(Ordering::Acquire) && !helper.closed.is_cancelled())
            .cloned()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn recording_helper(
        &self,
        generation: Incarnation,
        peer: &local_ipc::NativePeer,
    ) -> Option<RecordingHelper> {
        self.entries
            .lock()
            .ok()?
            .values()
            .find(|helper| helper.generation == generation)?
            .recording
            .as_ref()
            .filter(|registered| registered.matches(peer))
            .cloned()
    }

    fn reserve(
        &self,
        project: QueryProjectId,
        helper: Arc<Helper>,
    ) -> Result<Registration<'_>, Rejected> {
        let mut entries = self.entries.lock().map_err(|_| NO_HELPER)?;
        if self.closed.is_cancelled()
            || entries.len() >= MAX_HELPERS
            || entries.contains_key(&project)
            || entries
                .values()
                .any(|registered| registered.generation == helper.generation)
        {
            return Err("workbench_helper_busy");
        }
        entries.insert(project, helper.clone());
        Ok(Registration {
            registry: self,
            project,
            helper,
        })
    }
}

struct Registration<'a> {
    registry: &'a Registry,
    project: QueryProjectId,
    helper: Arc<Helper>,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.helper.closed.cancel();
        if let Ok(mut entries) = self.registry.entries.lock() {
            entries.remove(&self.project);
        }
    }
}

struct Helper {
    generation: Incarnation,
    ready: AtomicBool,
    closed: CancellationToken,
    requests: mpsc::Sender<Command>,
    conversations: tokio::sync::Mutex<Conversations>,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    recording: Option<RecordingHelper>,
}

/// Immutable evidence from the retained, installed-image-verified helper
/// registration. Only the native registration owns this credential.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[derive(Clone)]
pub(super) struct RecordingHelper {
    pub(super) project: QueryProjectId,
    pub(super) generation: Incarnation,
    pub(super) peer: Arc<local_ipc::NativePeer>,
    pub(super) closed: CancellationToken,
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
impl RecordingHelper {
    pub(super) fn live(&self) -> bool {
        !self.closed.is_cancelled() && local_ipc::peer_image_is_current(&self.peer)
    }

    fn matches(&self, peer: &local_ipc::NativePeer) -> bool {
        self.live() && local_ipc::same_live_peer(&self.peer, peer)
    }
}

#[derive(Default)]
struct Conversations {
    previews: BTreeMap<Incarnation, Pending>,
    spent: BTreeSet<TurnKey>,
}

struct Pending {
    click: Incarnation,
    selection: WindowScopeSelection,
    scope: Arc<Scope>,
    publication: WorkbenchPublicationBinding,
    packet: TurnRequest,
    binding: WorkbenchAdmissionBinding,
}

struct Command {
    request: WorkbenchOwnerRequest,
    fence: Option<Arc<Scope>>,
    publication: Option<(WindowScopeSelection, WorkbenchPublicationBinding)>,
    reply: oneshot::Sender<WorkbenchOwnerOutcome>,
}

pub(super) fn admin_handler(
    state: Arc<OnceLock<Weak<State>>>,
) -> airk_https::admin_plane::BrowserWorkbench {
    Arc::new(move |project, request| {
        let state = state.get().and_then(Weak::upgrade);
        Box::pin(async move {
            let state = state.ok_or("service_draining")?;
            if let BrowserWorkbenchCall::Scope(selection) = request {
                let scope = observe(&state, project, &selection).await?;
                let observation = scope.resolved.observation().map_err(|_| SHIFTED)?;
                return serde_json::to_value(observation).map_err(|_| SHIFTED);
            }
            if let BrowserWorkbenchCall::Disposition(input) = request {
                return super::record_transfer::project_disposition(&state, project, *input, None)
                    .await;
            }
            if let BrowserWorkbenchCall::Recipe(input) = request {
                return super::record_transfer::browser_recipe(&state, project, *input).await;
            }
            let unavailable = match &request {
                BrowserWorkbenchCall::DecidePermission(_) => PERMISSION_STALE,
                _ => NO_HELPER,
            };
            let helper = state.browser_workbench.lookup(project).ok_or(unavailable)?;
            helper.call(&state, project, request).await
        })
    })
}

pub(super) fn event_source(
    state: Arc<OnceLock<Weak<State>>>,
) -> airk_https::admin_plane::BrowserEventSource {
    Arc::new(move |project| {
        let state = state.get().and_then(Weak::upgrade)?;
        let helper = state.browser_workbench.lookup(project)?;
        Some(Arc::new(TurnEvents(helper)))
    })
}

struct TurnEvents(Arc<Helper>);

impl airk_https::admin_plane::WorkbenchEventSource for TurnEvents {
    fn owner_id(&self) -> Incarnation {
        self.0.generation
    }

    fn is_live(&self) -> bool {
        !self.0.closed.is_cancelled()
    }

    fn read(
        &self,
        query: airk_https::admin_plane::WorkbenchRead,
    ) -> Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        airk_core::service_events::workbench::WorkbenchEventPage,
                        airk_endpoint::admin_contract::workbench_events::WorkbenchStreamResync,
                    >,
                > + Send,
        >,
    > {
        let helper = self.0.clone();
        Box::pin(async move { helper.observe_turn(query).await })
    }
}

impl Helper {
    async fn observe_turn(
        &self,
        query: airk_https::admin_plane::WorkbenchRead,
    ) -> Result<
        airk_core::service_events::workbench::WorkbenchEventPage,
        airk_endpoint::admin_contract::workbench_events::WorkbenchStreamResync,
    > {
        use airk_core::service_events::{
            workbench::{
                WORKBENCH_EVENT_PAGE_LIMIT, WorkbenchEventPage, WorkbenchEventPosition,
                WorkbenchEventScope, WorkbenchEventSnapshot, WorkbenchNativeEvent,
            },
            workbench_lifecycle::WorkbenchTurnCursor,
        };
        use airk_endpoint::admin_contract::workbench_events::WorkbenchStreamResync as End;

        let WorkbenchEventScope::Turn {
            conversation_id,
            click_id,
        } = query.scope
        else {
            return Err(End::ScopeEnded);
        };
        if !self
            .conversations
            .lock()
            .await
            .spent
            .contains(&(conversation_id, click_id))
        {
            return Err(End::ScopeEnded);
        }
        let after = query.position.as_ref().map_or(0, |position| position.after);
        let cursor = if after == 0 {
            None
        } else {
            Some(WorkbenchTurnCursor {
                owner_id: self.generation,
                conversation_id,
                click_id,
                sequence: u32::try_from(after).map_err(|_| End::CursorUnavailable)?,
            })
        };
        let response = self
            .request(
                WorkbenchOwnerRequest::Read {
                    conversation_id,
                    click_id,
                    cursor,
                },
                None,
            )
            .await
            .map_err(|_| End::OwnerEnded)?;
        let WorkbenchOwnerOutcome::TurnRead {
            turn,
            events,
            next_cursor,
            gap,
        } = response
        else {
            return Err(End::ScopeEnded);
        };
        if next_cursor.as_ref() != events.last().map(|event| event.cursor()) {
            return Err(End::NativeGap);
        }
        let tail = WorkbenchEventPosition {
            source_generation: self.generation,
            scope: query.scope,
            after: next_cursor
                .as_ref()
                .map_or(after, |cursor| u64::from(cursor.sequence)),
            through: None,
        };
        if query.current {
            if gap && next_cursor.is_none() {
                return Err(End::NativeGap);
            }
            if let Some(event) = events.into_iter().last() {
                WorkbenchNativeEvent::Owner {
                    event: Box::new(event),
                }
                .scoped_sequence(&tail.scope, self.generation)
                .map_err(|_| End::NativeGap)?;
            }
            return Ok(WorkbenchEventPage {
                events: Vec::new(),
                snapshot: Some(WorkbenchEventSnapshot::Turn { turn }),
                next: None,
                tail,
                gap: false,
            });
        }
        if gap {
            return Err(End::NativeGap);
        }
        let through = query
            .position
            .and_then(|position| position.through)
            .unwrap_or(tail.after);
        let mut page = Vec::new();
        let mut last = after;
        for event in events {
            let event = WorkbenchNativeEvent::Owner {
                event: Box::new(event),
            };
            let sequence = event
                .scoped_sequence(&tail.scope, self.generation)
                .map_err(|_| End::NativeGap)?;
            if sequence > through || page.len() == WORKBENCH_EVENT_PAGE_LIMIT {
                break;
            }
            last = sequence;
            page.push(event);
        }
        let next = (last < through).then(|| WorkbenchEventPosition {
            after: last,
            through: Some(through),
            ..tail.clone()
        });
        Ok(WorkbenchEventPage {
            events: page,
            snapshot: None,
            next,
            tail,
            gap: false,
        })
    }
}

pub(super) async fn register(
    mut stream: local_ipc::Stream,
    state: Arc<State>,
    project: Option<QueryProjectId>,
    folder: &str,
    generation: Incarnation,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))] peer: Option<
        Arc<local_ipc::NativePeer>,
    >,
) -> Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if !peer.as_ref().is_some_and(|peer| peer.is_live()) {
        return refusal(&mut stream, NO_HELPER).await;
    }
    let result = resolve_registration(&state, project, folder, generation).await;
    let (project, port) = match result {
        Ok(binding) => binding,
        Err(code) => return refusal(&mut stream, code).await,
    };
    let registry = &state.browser_workbench;
    let (requests, commands) = mpsc::channel(2);
    let closed = registry.closed.child_token();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let live_peer = peer.clone().expect("native helper peer verified");
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let recording = match (peer, state.recording.get()) {
        (Some(peer), Some(recording))
            if tokio::time::timeout(
                std::time::Duration::from_secs(2),
                recording.qualified(&peer),
            )
            .await
            .is_ok_and(|qualified| qualified) =>
        {
            Some(RecordingHelper {
                project,
                generation,
                peer,
                closed: closed.clone(),
            })
        }
        _ => None,
    };
    let helper = Arc::new(Helper {
        generation,
        requests,
        ready: AtomicBool::new(false),
        closed,
        conversations: Default::default(),
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        recording,
    });
    let registration = match registry.reserve(project, helper.clone()) {
        Ok(registration) => registration,
        Err(code) => return refusal(&mut stream, code).await,
    };
    local_ipc::write_message(
        &mut stream,
        &ControlResponse::WorkbenchHelperRegistered { project, port },
        HELPER_FRAME_DEADLINE,
    )
    .await?;
    #[cfg(windows)]
    let result = drive(stream, Arc::downgrade(&state), &helper, commands).await;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let result = tokio::select! {
        result = drive(stream, Arc::downgrade(&state), &helper, commands) => result,
        _ = observe_helper_exit(&live_peer) => Ok(()),
    };
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let result = drive(stream, Arc::downgrade(&state), &helper, commands).await;
    drop(registration);
    result
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn observe_helper_exit(peer: &local_ipc::NativePeer) {
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(100));
    while peer.image_is_current() {
        tick.tick().await;
    }
}

async fn refusal(stream: &mut local_ipc::Stream, code: Rejected) -> Result<()> {
    local_ipc::write_message(
        stream,
        &ControlResponse::Failure { code: code.into() },
        HELPER_FRAME_DEADLINE,
    )
    .await
}

async fn resolve_registration(
    state: &State,
    requested: Option<QueryProjectId>,
    folder: &str,
    generation: Incarnation,
) -> Result<(QueryProjectId, u16), Rejected> {
    if !cfg!(any(windows, target_os = "linux", target_os = "macos"))
        || generation.as_bytes() == &[0; 16]
        || state.draining.load(Ordering::Acquire)
    {
        return Err(NO_HELPER);
    }
    let endpoint = state
        .http
        .get()
        .ok_or(NO_HELPER)?
        .descriptor()
        .map_err(|_| NO_HELPER)?;
    let listing = open_reads::listing(state, true).await?;
    let folder = PathBuf::from(folder);
    let project = tokio::task::spawn_blocking(move || project_at(&listing, &folder, requested))
        .await
        .map_err(|_| NO_HELPER)??;
    Ok((project, endpoint.url.port()))
}

fn project_at(
    listing: &CatalogListing,
    folder: &Path,
    requested: Option<QueryProjectId>,
) -> Result<QueryProjectId, Rejected> {
    if let Some(id) = requested {
        return listing
            .projects
            .iter()
            .any(|project| project.id == id)
            .then_some(id)
            .ok_or("workbench_project_unavailable");
    }
    let folder = folder
        .canonicalize()
        .map_err(|_| "workbench_project_unavailable")?;
    let mut projects = BTreeMap::new();
    for member in &listing.memberships {
        for source in listing
            .sources
            .iter()
            .filter(|source| source.enabled && source.index_id == member.index_id)
        {
            for atom in member
                .scope
                .iter()
                .filter(|atom| atom.source_root_id == source.id && atom.kind == PathScope::Subtree)
            {
                let Ok(root) = Path::new(&source.canonical_path)
                    .join(&atom.path)
                    .canonicalize()
                else {
                    continue;
                };
                if folder.starts_with(&root) {
                    let depth = root.components().count();
                    projects
                        .entry(member.project_id)
                        .and_modify(|best: &mut usize| *best = (*best).max(depth))
                        .or_insert(depth);
                }
            }
        }
    }
    let depth = projects
        .values()
        .copied()
        .max()
        .ok_or("workbench_project_unavailable")?;
    let mut best = projects
        .into_iter()
        .filter(|(_, current)| *current == depth);
    let id = best.next().ok_or("workbench_project_unavailable")?.0;
    if best.next().is_some() {
        return Err("workbench_project_required");
    }
    Ok(id)
}

async fn drive(
    stream: impl tokio::io::AsyncRead + AsyncWrite + Unpin + Send + 'static,
    state: Weak<State>,
    helper: &Helper,
    mut commands: mpsc::Receiver<Command>,
) -> Result<()> {
    let (mut input, mut output) = tokio::io::split(stream);
    let (frames, mut incoming) = mpsc::channel(1);
    let closed = helper.closed.clone();
    let reader = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = closed.cancelled() => break,
                next = read_helper_frame::<_, WorkbenchOwnerOutputFrame>(&mut input, HELPER_REPLY_BYTES) => {
                    let Ok(Some(frame)) = next else { break };
                    if frames.send(frame).await.is_err() { break; }
                }
            }
        }
    });
    let result = async {
        let hello = relay(&mut output, &mut incoming, WorkbenchOwnerRequest::Hello {
            protocol: 1, owner_kind: WorkbenchOwnerKind::BrowserPage
        }, None).await?;
        ensure!(matches!(hello, WorkbenchOwnerOutcome::Hello { protocol: 1, owner_id, lease_ms: 0 } if owner_id == helper.generation), "helper hello mismatch");
        helper.ready.store(true, Ordering::Release);
        loop {
            tokio::select! {
                biased;
                _ = helper.closed.cancelled() => break,
                frame = incoming.recv() => {
                    if frame.is_none() { break; }
                    ensure!(matches!(frame, Some(WorkbenchOwnerOutputFrame::Event(_))), "unsolicited Workbench reply");
                }
                command = commands.recv() => {
                    let Some(command) = command else { break };
                    if let Some((selection, binding)) = &command.publication {
                        let scope = command.fence.as_deref().context("missing Workbench Send scope")?;
                        let fresh = match state.upgrade() {
                            Some(state) => publication_binding(&state, scope, selection).await,
                            None => Err(PUBLICATION_CHANGED),
                        };
                        if let Err(code) = fresh.and_then(|fresh| binding.require_current(&fresh)) {
                            let WorkbenchOwnerRequest::Send(send) = &command.request else {
                                anyhow::bail!("publication fence applied to an operation other than Send");
                            };
                            relay(&mut output, &mut incoming, revoke_claim(helper.generation, send.conversation_id), None).await?;
                            let _ = command.reply.send(WorkbenchOwnerOutcome::Refused {
                                code: code.into(), retryable: code == PUBLICATION_UNVERIFIED,
                            });
                            continue;
                        }
                    }
                    let outcome = relay(&mut output, &mut incoming, command.request, command.fence.as_deref()).await?;
                    let _ = command.reply.send(outcome);
                }
            }
        }
        Ok(())
    }.await;
    reader.abort();
    let _ = reader.await;
    result
}

async fn relay(
    output: &mut (impl AsyncWrite + Unpin),
    replies: &mut mpsc::Receiver<WorkbenchOwnerOutputFrame>,
    request: WorkbenchOwnerRequest,
    fence: Option<&Scope>,
) -> Result<WorkbenchOwnerOutcome> {
    let id = new_instance_id()?;
    let frame = WorkbenchOwnerRequestFrame {
        id,
        request: serde_json::value::to_raw_value(&request)?,
    };
    local_ipc::write_message_limited(
        &mut FencedOutput { output, fence },
        &frame,
        HELPER_FRAME_DEADLINE,
        HELPER_REQUEST_BYTES,
    )
    .await?;
    tokio::time::timeout(HELPER_FRAME_DEADLINE, async {
        loop {
            match replies
                .recv()
                .await
                .context("Workbench helper disconnected")?
            {
                WorkbenchOwnerOutputFrame::Reply(reply) if reply.id == id => {
                    return Ok(reply.outcome);
                }
                WorkbenchOwnerOutputFrame::Reply(_) => {
                    anyhow::bail!("Workbench helper reply identity differs")
                }
                WorkbenchOwnerOutputFrame::Event(_) => {}
            }
        }
    })
    .await?
}

struct FencedOutput<'a, W> {
    output: &'a mut W,
    fence: Option<&'a Scope>,
}

impl<W: AsyncWrite + Unpin> AsyncWrite for FencedOutput<'_, W> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        fence_poll(this.fence, || {
            Pin::new(&mut *this.output).poll_write(cx, bytes)
        })
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        fence_poll(this.fence, || Pin::new(&mut *this.output).poll_flush(cx))
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut *self.output).poll_shutdown(cx)
    }
}

fn fence_poll<T>(
    fence: Option<&Scope>,
    effect: impl FnOnce() -> Poll<std::io::Result<T>>,
) -> Poll<std::io::Result<T>> {
    let Some(scope) = fence else { return effect() };
    scope
        .gate
        .with_live_selection(scope.ticket, &scope.reference, effect)
        .unwrap_or_else(|_| {
            Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                SHIFTED,
            )))
        })
}

pub(super) struct Scope {
    gate: NativeCatalogAdmission,
    selection_control: Option<airk_supervisor::project_supervisor::CatalogControlHandle>,
    runtime: tokio::runtime::Handle,
    ticket: IssueTicket,
    pub(super) reference: SelectionScopeRef,
    pub(super) resolved: ResolvedSelection,
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
impl Scope {
    pub(super) fn recording_selection(
        &self,
    ) -> crate::workbench_records::binding::RecordingSelection {
        crate::workbench_records::binding::RecordingSelection {
            gate: self.gate.clone(),
            ticket: self.ticket,
            reference: self.reference,
        }
    }

    pub(super) fn recording_live(&self) -> bool {
        self.gate
            .with_live_selection(self.ticket, &self.reference, || ())
            .is_ok()
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        let pairs = self
            .gate
            .revoke_selection(&[self.reference.grant_nonce])
            .unwrap_or_default();
        if let (false, Some(control)) = (pairs.is_empty(), self.selection_control.clone()) {
            drop(
                self.runtime
                    .spawn_blocking(move || control.revoke_selection_scopes(pairs)),
            );
        }
    }
}

pub(super) async fn observe(
    state: &State,
    project: QueryProjectId,
    selection: &WindowScopeSelection,
) -> Result<Arc<Scope>, Rejected> {
    if selection.project_ids.as_slice() != [project] {
        return Err(SHIFTED);
    }
    let gate = state.catalog_gate.clone().ok_or(SHIFTED)?;
    let ticket = gate
        .begin_issue(selection.namespace, selection.expected_catalog_revision)
        .map_err(|_| SHIFTED)?;
    let control = state.control_root.clone();
    let window = selection.clone();
    let nonce = new_instance_id().map_err(|_| NO_HELPER)?;
    let instance = state.instance;
    let (reference, resolved) = tokio::task::spawn_blocking(move || {
        let (scope_identity, catalog_revision) = scope_grant::check(&control, &window, None, None)?;
        let reference = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            scope_identity,
            catalog_revision,
            service_instance: instance,
            grant_nonce: nonce,
        };
        let resolved =
            airk_frontend::combined_frontend::observe_selection(&control, &reference, &window)
                .map_err(|_| SHIFTED.to_owned())?;
        Ok::<_, String>((reference, resolved))
    })
    .await
    .map_err(|_| SHIFTED)?
    .map_err(|_| SHIFTED)?;
    gate.check_issue(ticket).map_err(|_| SHIFTED)?;
    gate.register_selection(&reference).map_err(|_| SHIFTED)?;
    Ok(Arc::new(Scope {
        gate,
        selection_control: state.selection_control.clone(),
        runtime: tokio::runtime::Handle::current(),
        ticket,
        reference,
        resolved,
    }))
}

async fn publication_binding(
    state: &Arc<State>,
    scope: &Scope,
    selection: &WindowScopeSelection,
) -> Result<WorkbenchPublicationBinding, Rejected> {
    use super::tools_call::{self, SelectionGrant};

    if scope.selection_control.is_none() {
        return Err(PUBLICATION_CHANGED);
    }
    let observation = scope
        .resolved
        .observation()
        .map_err(|_| PUBLICATION_CHANGED)?;
    let tool = "airk_list_files";
    let result = tools_call::selection_read(
        state,
        &SelectionGrant {
            selection: selection.clone(),
            scope_identity: scope.reference.scope_identity,
            selection_ref: scope.reference,
        },
        tool.into(),
        WorkbenchPublicationBinding::observation_arguments(&observation),
        airk_core::service::ToolResponseMode::Full,
        airk_core::usage::ClientFamily::Workbench,
        tools_call::read_context(tool, None).map_err(|_| PUBLICATION_UNVERIFIED)?,
        crate::workbench_records::reads::Caller::Owner,
    )
    .await
    .map_err(|error| match error {
        tools_call::SelectionRead::Refused(
            "catalog_revision_changed" | "scoped_read_unavailable" | "scope_refused",
        ) => PUBLICATION_CHANGED,
        _ => PUBLICATION_UNVERIFIED,
    })?;
    observed_binding(&result, &observation)
}

fn observed_binding(
    result: &Value,
    observation: &airk_core::combined_reads::SelectedScopeObservation,
) -> Result<WorkbenchPublicationBinding, Rejected> {
    let binding = WorkbenchPublicationBinding::from_read(result)?;
    (&binding.scope == observation)
        .then_some(binding)
        .ok_or(PUBLICATION_CHANGED)
}

fn origin_allowed(scope: &ResolvedSelection, origin: &QualifiedOrigin) -> bool {
    scope.member(origin.index_id).is_some_and(|member| {
        !origin.project_ids.is_empty()
            && origin
                .project_ids
                .iter()
                .all(|id| member.project_ids().contains(id))
            && member.scope.iter().any(|atom| {
                atom.matches_canonical(origin.source_root_id, &origin.source_relative_path)
            })
    })
}

async fn admitted_folder(
    state: &State,
    scope: &ResolvedSelection,
    folder: &str,
) -> Result<String, Rejected> {
    let listing = open_reads::listing(state, true).await?;
    if listing.revision != Some(scope.selection.catalog_revision) {
        return Err(SHIFTED);
    }
    let scope = scope.clone();
    let folder = PathBuf::from(folder);
    tokio::task::spawn_blocking(move || {
        if !folder.is_absolute() {
            return Err(SHIFTED);
        }
        let folder = folder.canonicalize().map_err(|_| SHIFTED)?;
        if !folder.is_dir() {
            return Err(SHIFTED);
        }
        let admitted = listing
            .sources
            .iter()
            .filter(|source| source.enabled)
            .any(|source| {
                scope.member(source.index_id).is_some_and(|member| {
                    member.scope.iter().any(|atom| {
                        if atom.kind != PathScope::Subtree || atom.source_root_id != source.id {
                            return false;
                        }
                        let Ok(root) = Path::new(&source.canonical_path).canonicalize() else {
                            return false;
                        };
                        root.join(&atom.path).canonicalize().is_ok_and(|allowed| {
                            allowed.starts_with(&root) && folder.starts_with(&allowed)
                        })
                    })
                })
            });
        if !admitted {
            return Err(SHIFTED);
        }
        folder.to_str().map(str::to_owned).ok_or(SHIFTED)
    })
    .await
    .map_err(|_| SHIFTED)?
}

fn revoke_claim(
    owner_generation: Incarnation,
    conversation_id: Incarnation,
) -> WorkbenchOwnerRequest {
    WorkbenchOwnerRequest::WorkbenchAdmissionClaim(Box::new(
        WorkbenchAdmissionControl::ScopeChanged {
            owner_generation,
            conversation_id,
        },
    ))
}

impl Helper {
    async fn request(
        &self,
        request: WorkbenchOwnerRequest,
        fence: Option<Arc<Scope>>,
    ) -> Result<WorkbenchOwnerOutcome, Rejected> {
        self.request_fenced(request, fence, None).await
    }

    async fn request_fenced(
        &self,
        request: WorkbenchOwnerRequest,
        fence: Option<Arc<Scope>>,
        publication: Option<(WindowScopeSelection, WorkbenchPublicationBinding)>,
    ) -> Result<WorkbenchOwnerOutcome, Rejected> {
        let (reply, response) = oneshot::channel();
        self.requests
            .try_send(Command {
                request,
                fence,
                publication,
                reply,
            })
            .map_err(|_| NO_HELPER)?;
        tokio::select! {
            _ = self.closed.cancelled() => Err(NO_HELPER),
            outcome = response => outcome.map_err(|_| NO_HELPER),
        }
    }

    async fn feedback(&self, action: BrowserFeedbackRequest) -> Result<Value, Rejected> {
        if action
            .generation()
            .is_some_and(|generation| generation != self.generation)
        {
            return Err("feedback_review_stale");
        }
        let reply = self.request(action.into_owner(), None).await?;
        let public = BrowserFeedbackResult::from_owner(self.generation, reply)?;
        serde_json::to_value(public).map_err(|_| "feedback_unavailable")
    }

    async fn call(
        &self,
        state: &Arc<State>,
        project: QueryProjectId,
        call: BrowserWorkbenchCall,
    ) -> Result<Value, Rejected> {
        match call {
            BrowserWorkbenchCall::Capabilities => {
                let WorkbenchOwnerOutcome::Capabilities { clients } = self
                    .request(WorkbenchOwnerRequest::Capabilities {}, None)
                    .await?
                else {
                    return Err(NO_HELPER);
                };
                Ok(
                    json!({"status":"capabilities","owner_generation":self.generation,"clients":clients}),
                )
            }
            BrowserWorkbenchCall::Feedback(action) => self.feedback(action).await,
            BrowserWorkbenchCall::ReviewSkills { agent } => {
                self.skills(WorkbenchOwnerRequest::ReviewSkills { agent })
                    .await
            }
            BrowserWorkbenchCall::ChangeSkill(change) => {
                self.skills(WorkbenchOwnerRequest::ChangeSkill(change))
                    .await
            }
            BrowserWorkbenchCall::ReviewPermission(query) => {
                self.permission(WorkbenchOwnerRequest::ReviewPermission(query))
                    .await
            }
            BrowserWorkbenchCall::UpdatePermission(update) => {
                self.permission(WorkbenchOwnerRequest::UpdatePermission(update))
                    .await
            }
            BrowserWorkbenchCall::ScoringReview => {
                match self
                    .request(WorkbenchOwnerRequest::ScoringReview {}, None)
                    .await?
                {
                    WorkbenchOwnerOutcome::ScoringReviewed { download } => {
                        serde_json::to_value(download).map_err(|_| "scoring_offer_unavailable")
                    }
                    _ => Err("scoring_offer_unavailable"),
                }
            }
            BrowserWorkbenchCall::ScoringDownload(input) => {
                match self
                    .request(WorkbenchOwnerRequest::ScoringDownload(input), None)
                    .await?
                {
                    WorkbenchOwnerOutcome::ScoringStarted {} => {
                        Ok(json!({"status":"scoring_started"}))
                    }
                    _ => Err("scoring_download_refused"),
                }
            }
            BrowserWorkbenchCall::Scope(_)
            | BrowserWorkbenchCall::Recipe(_)
            | BrowserWorkbenchCall::Disposition(_) => Err(SHIFTED),
            BrowserWorkbenchCall::Prepare(input) => self.prepare(state, project, *input).await,
            BrowserWorkbenchCall::Confirm(input) => self.confirm(state, project, input).await,
            BrowserWorkbenchCall::Read(input) => self.address(input, false).await,
            BrowserWorkbenchCall::Stop(input) => self.address(input, true).await,
            BrowserWorkbenchCall::DecidePermission(input) => self.decide_permission(input).await,
        }
    }

    async fn skills(&self, request: WorkbenchOwnerRequest) -> Result<Value, Rejected> {
        project_skill_result(self.request(request, None).await?)
    }

    async fn permission(&self, request: WorkbenchOwnerRequest) -> Result<Value, Rejected> {
        match self.request(request, None).await? {
            WorkbenchOwnerOutcome::PermissionReviewed { review } => {
                serde_json::to_value(review).map_err(|_| "workbench_permission_policy_unavailable")
            }
            _ => Err("workbench_permission_policy_unavailable"),
        }
    }

    async fn prepare(
        &self,
        state: &Arc<State>,
        project: QueryProjectId,
        input: BrowserPrepareTurn,
    ) -> Result<Value, Rejected> {
        let mut conversations = self.conversations.lock().await;
        if !conversations.previews.contains_key(&input.conversation_id)
            && conversations.previews.len() >= MAX_CONVERSATIONS
        {
            return Err("workbench_admission_capacity");
        }
        let scope = observe(state, project, &input.selection).await?;
        if input.draft.read_scope_id != scope.reference.scope_identity
            || input
                .draft
                .evidence
                .iter()
                .filter(|row| !row.removed)
                .any(|row| match &row.origin {
                    airk_core::workbench_packet::EvidenceOrigin::Source(origin) => {
                        !origin_allowed(&scope.resolved, origin)
                    }
                    airk_core::workbench_packet::EvidenceOrigin::Screen(origin) => {
                        origin.screen_context.read_scope_id != scope.reference.scope_identity
                    }
                })
        {
            return Err(SHIFTED);
        }
        let working_directory =
            admitted_folder(state, &scope.resolved, &input.working_directory).await?;
        let publication = publication_binding(state, &scope, &input.selection).await?;
        let conversation_id = input.conversation_id;
        conversations.previews.remove(&conversation_id);
        let sent = self
            .request(
                WorkbenchOwnerRequest::PrepareTurn(Box::new(WorkbenchPrepareTurn {
                    conversation_id,
                    draft: input.draft,
                    viewed_revision: input.viewed_revision,
                    captured_scope: publication.scope.clone(),
                    preview_binding: Some(Box::new(publication.clone())),
                    adapter_id: input.adapter_id,
                    working_directory,
                    history: input.history,
                    turn_kind: input.turn_kind,
                    edit_mode: input.edit_mode,
                    permission_revision: input.permission_revision,
                })),
                Some(scope.clone()),
            )
            .await?;
        scope
            .gate
            .with_live_selection(scope.ticket, &scope.reference, || ())
            .map_err(|_| SHIFTED)?;
        let WorkbenchOwnerOutcome::TurnPrepared {
            result, binding, ..
        } = sent
        else {
            return Err(refused(&sent));
        };
        let click_id = if let TurnOutcome::Ready { request, .. } = &result.outcome {
            let click = new_instance_id().map_err(|_| NO_HELPER)?;
            conversations.previews.insert(
                conversation_id,
                Pending {
                    click,
                    selection: input.selection,
                    scope,
                    publication,
                    packet: (**request).clone(),
                    binding: (*binding).clone(),
                },
            );
            Some(click)
        } else {
            None
        };
        let outcome = BrowserPreviewOutcome::from(result.outcome);
        let binding = BrowserPreviewBinding {
            adapter_id: binding.adapter_id,
            adapter_version: binding.adapter_version,
            destination: binding.destination,
            working_directory: binding.working_directory,
            intended_write_folder: binding.intended_write_folder,
            turn_kind: binding.turn_kind,
            effective_edit_mode: binding.effective_edit_mode,
            permission_revision: binding.permission_revision,
        };
        serde_json::to_value(BrowserPreview {
            owner_generation: self.generation,
            click_id,
            binding,
            outcome,
        })
        .map_err(|_| NO_HELPER)
    }

    async fn confirm(
        &self,
        state: &Arc<State>,
        project: QueryProjectId,
        input: BrowserConfirmTurn,
    ) -> Result<Value, Rejected> {
        let key = (input.conversation_id, input.click_id);
        let mut conversations = self.conversations.lock().await;
        if conversations.spent.contains(&key) {
            let status = self
                .turn_outcome(input.conversation_id, input.click_id, false)
                .await;
            return Ok(status.map_or_else(
                |_| json!({"status":"unknown"}),
                |outcome| confirmation(&outcome),
            ));
        }
        let Some(preview) = conversations.previews.get(&input.conversation_id) else {
            return Err(SHIFTED);
        };
        if preview.click != input.click_id {
            return Err(SHIFTED);
        }
        if conversations.spent.len() >= MAX_CONVERSATIONS {
            return Err("workbench_admission_capacity");
        }
        let preview = conversations
            .previews
            .remove(&input.conversation_id)
            .ok_or(SHIFTED)?;
        let observed = async {
            // The publication authority includes the grant nonce. Read again
            // through the preview's live grant so both observations name it.
            let scope = preview.scope.clone();
            if preview.selection.project_ids.as_slice() != [project] {
                return Err(PUBLICATION_CHANGED);
            }
            scope
                .gate
                .with_live_selection(scope.ticket, &scope.reference, || ())
                .map_err(|_| PUBLICATION_CHANGED)?;
            if admitted_folder(state, &scope.resolved, &preview.binding.working_directory).await?
                != preview.binding.working_directory
            {
                return Err(SHIFTED);
            }
            let current = publication_binding(state, &scope, &preview.selection).await?;
            Ok((scope, current))
        }
        .await;
        let (scope, current) = match observed {
            Ok(observed) => observed,
            Err(code) => {
                let _ = self
                    .request(revoke_claim(self.generation, input.conversation_id), None)
                    .await;
                return Err(code);
            }
        };
        conversations.spent.insert(key);
        let held = self
            .request(
                WorkbenchOwnerRequest::WorkbenchAdmissionClaim(Box::new(
                    WorkbenchAdmissionControl::Prepared {
                        conversation_id: input.conversation_id,
                        click_id: input.click_id,
                        packet_id: preview.packet.packet_id(),
                        current_scope: Box::new(current.scope.clone()),
                        preview_binding: Some(Box::new(preview.publication.clone())),
                        current_binding: Some(Box::new(current)),
                    },
                )),
                Some(scope.clone()),
            )
            .await?;
        if !matches!(held, WorkbenchOwnerOutcome::WorkbenchAdmissionHeld {}) {
            return Err(refused(&held));
        }
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        if let (Some(recorder), Some(helper), Ok(conversation_id), Ok(click_id)) = (
            state.recording.get(),
            self.recording.clone(),
            input.conversation_id.try_into(),
            input.click_id.try_into(),
        ) {
            // Recording uses only the original staged packet and the server's
            // still-admitted scope. A refusal leaves the independent Send intact.
            let _ = recorder
                .authorize_browser(
                    helper,
                    scope.clone(),
                    preview.selection.clone(),
                    airk_ipc::workbench_recording::Authorization::Prepared {
                        conversation_id,
                        click_id,
                        packet_id: preview.packet.packet_id(),
                        packet_sha256: preview.packet.packet_sha256(),
                        read_scope_id: preview.packet.read_scope_id(),
                    },
                )
                .await;
        }
        let response = self
            .request_fenced(
                WorkbenchOwnerRequest::Send(Box::new(WorkbenchSendTurn {
                    conversation_id: input.conversation_id,
                    click_id: input.click_id,
                    packet: serde_json::value::to_raw_value(&preview.packet)
                        .map_err(|_| SHIFTED)?,
                    adapter_id: preview.binding.adapter_id,
                    history: preview.binding.history,
                    turn_kind: preview.binding.turn_kind,
                    edit_mode: preview.binding.effective_edit_mode,
                    allow_subagents: false,
                })),
                Some(scope),
                Some((preview.selection, preview.publication)),
            )
            .await;
        if let Ok(outcome @ WorkbenchOwnerOutcome::Refused { code, .. }) = &response
            && matches!(code.as_str(), PUBLICATION_CHANGED | PUBLICATION_UNVERIFIED)
        {
            return Err(refused(outcome));
        }
        Ok(response.map_or_else(
            |_| json!({"status":"unknown"}),
            |outcome| confirmation(&outcome),
        ))
    }

    async fn decide_permission(&self, input: BrowserPermissionDecision) -> Result<Value, Rejected> {
        if self.generation != input.owner_generation
            || self.closed.is_cancelled()
            || !self
                .conversations
                .lock()
                .await
                .spent
                .contains(&(input.conversation_id, input.click_id))
        {
            return Err(PERMISSION_STALE);
        }
        let outcome = self
            .request(
                WorkbenchOwnerRequest::DecidePermission {
                    conversation_id: input.conversation_id,
                    click_id: input.click_id,
                    permission_id: input.permission_id,
                    choice_id: input.choice_id,
                },
                None,
            )
            .await
            .map_err(|_| PERMISSION_RELAY_UNAVAILABLE)?;
        match outcome {
            WorkbenchOwnerOutcome::PermissionRelayed { permission_id }
                if permission_id == input.permission_id =>
            {
                serde_json::to_value(BrowserPermissionOutcome::PermissionRelayed { permission_id })
                    .map_err(|_| PERMISSION_RELAY_UNAVAILABLE)
            }
            WorkbenchOwnerOutcome::Refused { code, .. } => Err(match code.as_str() {
                PERMISSION_STALE => PERMISSION_STALE,
                PERMISSION_CHOICE_REFUSED => PERMISSION_CHOICE_REFUSED,
                _ => PERMISSION_RELAY_UNAVAILABLE,
            }),
            _ => Err(PERMISSION_RELAY_UNAVAILABLE),
        }
    }

    async fn address(&self, input: BrowserTurnAddress, stop: bool) -> Result<Value, Rejected> {
        if input.owner_generation != self.generation
            || !self
                .conversations
                .lock()
                .await
                .spent
                .contains(&(input.conversation_id, input.click_id))
        {
            return Err("workbench_turn_not_found");
        }
        let response = self
            .turn_outcome(input.conversation_id, input.click_id, stop)
            .await?;
        match response {
            WorkbenchOwnerOutcome::Turn { .. } | WorkbenchOwnerOutcome::TurnRead { .. } => {
                serde_json::to_value(response).map_err(|_| NO_HELPER)
            }
            other => Err(refused(&other)),
        }
    }

    async fn turn_outcome(
        &self,
        conversation_id: Incarnation,
        click_id: Incarnation,
        stop: bool,
    ) -> Result<WorkbenchOwnerOutcome, Rejected> {
        let frame = if stop {
            WorkbenchOwnerRequest::Stop {
                conversation_id,
                click_id,
                child_id: None,
            }
        } else {
            WorkbenchOwnerRequest::Read {
                conversation_id,
                click_id,
                cursor: None,
            }
        };
        self.request(frame, None).await
    }
}

fn refused(outcome: &WorkbenchOwnerOutcome) -> Rejected {
    match outcome {
        WorkbenchOwnerOutcome::Refused { code, .. } => match code.as_str() {
            "workbench_packet_binding_mismatch" => SHIFTED,
            PUBLICATION_CHANGED => PUBLICATION_CHANGED,
            PUBLICATION_UNVERIFIED => PUBLICATION_UNVERIFIED,
            "workbench_route_unavailable" => "workbench_route_unavailable",
            "workbench_client_not_signed_in" => "workbench_client_not_signed_in",
            "workbench_client_auth_unavailable" => "workbench_client_auth_unavailable",
            "workbench_codex_import_timeout" => "workbench_codex_import_timeout",
            "workbench_codex_startup_unavailable" => "workbench_codex_startup_unavailable",
            "workbench_admission_capacity" => "workbench_admission_capacity",
            "workbench_active_turn_conflict" => "workbench_active_turn_conflict",
            "workbench_turn_not_found" => "workbench_turn_not_found",
            _ => NO_HELPER,
        },
        _ => NO_HELPER,
    }
}

fn confirmation(outcome: &WorkbenchOwnerOutcome) -> Value {
    let projection = match outcome {
        WorkbenchOwnerOutcome::Turn { turn } | WorkbenchOwnerOutcome::TurnRead { turn, .. } => {
            BrowserTurnConfirmation::Turn {
                phase: turn.phase,
                stop_status: turn.stop_status,
            }
        }
        WorkbenchOwnerOutcome::Refused { .. } => BrowserTurnConfirmation::Refused {
            code: refused(outcome),
        },
        _ => BrowserTurnConfirmation::Unknown,
    };
    serde_json::to_value(projection).unwrap_or_else(|_| json!({"status":"unknown"}))
}

// SPDX-License-Identifier: Apache-2.0
//! Project-bound relay on the connection opened by a user-started helper.
use super::{State, local_ipc, new_instance_id, open_reads, scope_grant};
use airk_catalog_control::catalog_admission::NativeCatalogAdmission;
use airk_core::{
    agent_scope::CatalogListing,
    combined_reads::ResolvedSelection,
    group_rules::GroupRule,
    identity::Incarnation,
    index_catalog::QueryProjectId,
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::{ControlResponse, WindowScopeSelection},
    workbench_owner::{
        WorkbenchOwnerKind, WorkbenchOwnerOutcome, WorkbenchOwnerOutputFrame,
        WorkbenchOwnerRequest, WorkbenchOwnerRequestFrame,
    },
};
use airk_endpoint::admin_contract::local::workbench::{
    BrowserWorkbenchCall,
    feedback::{BrowserFeedbackRequest, BrowserFeedbackResult},
};
use airk_ipc::workbench::{
    HELPER_FRAME_DEADLINE, HELPER_REPLY_BYTES, HELPER_REQUEST_BYTES, owner_reply_budget,
    read_helper_frame,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{
    io::AsyncWrite,
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

const MAX_HELPERS: usize = 8;
const NO_HELPER: &str = "workbench_helper_unavailable";
const SHIFTED: &str = "workbench_packet_binding_mismatch";
const TURNS_RETIRED: &str = "workbench_agent_turns_retired";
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
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    recording: Option<RecordingHelper>,
}

/// Immutable evidence from the retained, installed-image-verified helper
/// registration. Only the native registration owns this credential.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[derive(Clone)]
pub(super) struct RecordingHelper {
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

struct Command {
    request: WorkbenchOwnerRequest,
    reply: oneshot::Sender<WorkbenchOwnerOutcome>,
}

pub(super) fn admin_handler(
    state: Arc<OnceLock<Weak<State>>>,
) -> airk_https::admin_plane::BrowserWorkbench {
    Arc::new(move |project, request| {
        let state = state.clone();
        Box::pin(async move {
            let request = match request {
                BrowserWorkbenchCall::Prepare(_)
                | BrowserWorkbenchCall::Confirm(_)
                | BrowserWorkbenchCall::Read(_)
                | BrowserWorkbenchCall::Stop(_)
                | BrowserWorkbenchCall::DecidePermission(_) => return Err(TURNS_RETIRED),
                retained => retained,
            };
            let state = state
                .get()
                .and_then(Weak::upgrade)
                .ok_or("service_draining")?;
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
            let Some(helper) = state.browser_workbench.lookup(project) else {
                #[cfg(target_os = "linux")]
                if matches!(&request, BrowserWorkbenchCall::Capabilities)
                    && airk_process::unix_peer::require_socket_peer_proof().is_err_and(|error| {
                        error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>()
                    })
                {
                    return Err("recording_peer_proof_unavailable");
                }
                return Err(NO_HELPER);
            };
            helper.call(request).await
        })
    })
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
    let result = drive(stream, &helper, commands).await;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let result = tokio::select! {
        result = drive(stream, &helper, commands) => result,
        _ = observe_helper_exit(&live_peer) => Ok(()),
    };
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let result = drive(stream, &helper, commands).await;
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
            // The depth of the directory of a rule that holds the folder.
            let holds = |rule: &GroupRule| {
                let root = Path::new(&source.canonical_path)
                    .join(&rule.at.path)
                    .canonicalize()
                    .ok()?;
                folder.starts_with(&root).then(|| root.components().count())
            };
            let (included, excluded): (Vec<_>, Vec<_>) = member
                .rules
                .iter()
                .filter(|rule| rule.at.source_root_id == source.id)
                .partition(|rule| rule.mode.includes());
            if excluded.into_iter().any(|rule| holds(rule).is_some()) {
                continue;
            }
            if let Some(depth) = included.into_iter().filter_map(holds).max() {
                projects
                    .entry(member.project_id)
                    .and_modify(|best: &mut usize| *best = (*best).max(depth))
                    .or_insert(depth);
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
        }).await?;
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
                    let outcome = relay(&mut output, &mut incoming, command.request).await?;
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
) -> Result<WorkbenchOwnerOutcome> {
    let id = new_instance_id()?;
    let reply_budget = owner_reply_budget(&request, HELPER_FRAME_DEADLINE);
    let frame = WorkbenchOwnerRequestFrame {
        id,
        request: serde_json::value::to_raw_value(&request)?,
    };
    local_ipc::write_message_limited(output, &frame, HELPER_FRAME_DEADLINE, HELPER_REQUEST_BYTES)
        .await?;
    tokio::time::timeout(reply_budget, async {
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

pub(super) struct Scope {
    gate: NativeCatalogAdmission,
    selection_control: Option<airk_supervisor::project_supervisor::CatalogControlHandle>,
    runtime: tokio::runtime::Handle,
    pub(super) reference: SelectionScopeRef,
    pub(super) resolved: ResolvedSelection,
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
        reference,
        resolved,
    }))
}

impl Helper {
    async fn request(
        &self,
        request: WorkbenchOwnerRequest,
    ) -> Result<WorkbenchOwnerOutcome, Rejected> {
        let (reply, response) = oneshot::channel();
        self.requests
            .try_send(Command { request, reply })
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
        let reply = self.request(action.into_owner()).await?;
        let public = BrowserFeedbackResult::from_owner(self.generation, reply)?;
        serde_json::to_value(public).map_err(|_| "feedback_unavailable")
    }

    async fn call(&self, call: BrowserWorkbenchCall) -> Result<Value, Rejected> {
        match call {
            BrowserWorkbenchCall::Capabilities => {
                let WorkbenchOwnerOutcome::Capabilities { clients } =
                    self.request(WorkbenchOwnerRequest::Capabilities {}).await?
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
            BrowserWorkbenchCall::Scope(_)
            | BrowserWorkbenchCall::Recipe(_)
            | BrowserWorkbenchCall::Disposition(_) => Err(SHIFTED),
            BrowserWorkbenchCall::Prepare(_)
            | BrowserWorkbenchCall::Confirm(_)
            | BrowserWorkbenchCall::Read(_)
            | BrowserWorkbenchCall::Stop(_)
            | BrowserWorkbenchCall::DecidePermission(_) => Err(TURNS_RETIRED),
        }
    }

    async fn skills(&self, request: WorkbenchOwnerRequest) -> Result<Value, Rejected> {
        project_skill_result(self.request(request).await?)
    }

    async fn permission(&self, request: WorkbenchOwnerRequest) -> Result<Value, Rejected> {
        match self.request(request).await? {
            WorkbenchOwnerOutcome::PermissionReviewed { review } => {
                serde_json::to_value(review).map_err(|_| "workbench_permission_policy_unavailable")
            }
            _ => Err("workbench_permission_policy_unavailable"),
        }
    }
}

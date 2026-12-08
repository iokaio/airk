// SPDX-License-Identifier: Apache-2.0
//! Grant-bound combined reads. Native children retain their ordinary scoped IPC,
//! admission, revision, retry and delivery checks. This owner never indexes.
//!
//! One implementation serves every authority source (selection authority
//! spec §3.6): an in-memory window/admin selection grant ([`SelectionScope`])
//! and a U105 open agent read of whole indexes ([`OpenScope`]). Reviewed
//! catalog grants were removed (change-log entry 68 part 3). Only the [`Session`]
//! steps differ; fan-out, budgets, composition, continuations, verification
//! and failure shapes are shared.
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem, CatalogSource},
    combined_reads::{MemberAvailability, QuerySelection, ResolvedSelection, SharedBudgets},
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{
        CatalogRevision, GrantedMembership, IndexDefinition, IndexId, Membership, QueryProject,
        QueryProjectId,
    },
    scoped_reads::{
        ScopeReadRefused, ScopeSelectionObservation, SelectionOwnerKind, SelectionScopeRef,
        SourceDescriptor,
    },
    service::{CombinedDeliveryReceipt, WindowScopeSelection},
};
use airk_kernel::scoped_reads::{OpenReadAuthority, SelectionReadAuthority};
use airk_mcp::remote::{CombinedScope, RemoteFuture, RemoteTools};
use airk_store::service::registry::ServiceRegistry;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod agent;
mod cursor;
mod delivery;
mod document;
mod execution;
mod invocation;
mod member_runner;
mod snapshot;

use delivery::deliver_in_process;
#[cfg(test)]
use execution::observe_member;
use snapshot::{read_open_snapshot, read_selection_snapshot};

// A canonical body is bounded separately from its public MCP presentation.
// structuredContent retains N bytes; quoting the identical JSON in content
// adds at most 2N bytes. Native child IPC and stdio input bounds stay unchanged.
// The existing HTTP/MCP public envelope ceiling remains independent of the
// selected canonical read/plan output budget (see airk_mcp::remote).
const MAX_PUBLIC_TOOL_ENVELOPE_BYTES: usize = 1024 * 1024;
const PUBLIC_TRANSPORT_RESERVE: usize = 2048;
const DELIVERY_OBSERVATION_RESERVE: usize = 1024;

#[derive(Clone, Copy)]
enum ReplyBudget {
    Read,
    Plan { max_bytes: usize },
}
impl ReplyBudget {
    fn body_bytes(self) -> Result<usize> {
        match self {
            Self::Read => Ok(airk_core::MAX_RESPONSE_BYTES),
            Self::Plan { max_bytes } => {
                // The canonical Workbench validator owns this existing range.
                ensure!(
                    (1024..=524288).contains(&max_bytes),
                    "invalid plan output budget"
                );
                Ok(max_bytes)
            }
        }
    }
}
struct ReadAdmission {
    remaining_deadline_ms: Option<u64>,
    capacity: usize,
    context: airk_mcp::read_attempt::ReadAttemptContext,
    #[cfg(all(debug_assertions, feature = "test-support"))]
    agent_fixture_time: Option<(Instant, Instant)>,
}

/// Recheck a finished canonical read envelope after an additive projection.
pub fn check_public_reply(result: &Value) -> Result<()> {
    check_public_reply_budget(result, ReplyBudget::Read)
}

fn check_public_reply_budget(result: &Value, budget: ReplyBudget) -> Result<()> {
    let maximum = budget.body_bytes()?;
    // Check actual serialized data before and after the typed delivery receipt.
    // A guessed receipt reservation must not reject a complete fitting reply.
    airk_core::index_catalog::encoded_size(&canonical_body(result), maximum)
        .map_err(|_| airk_kernel::combined_reads::CombinedReplyBudget)?;
    airk_core::index_catalog::encoded_size(
        result,
        (3 * maximum + 4096).min(MAX_PUBLIC_TOOL_ENVELOPE_BYTES - PUBLIC_TRANSPORT_RESERVE),
    )
    .map_err(|_| airk_kernel::combined_reads::CombinedReplyBudget)?;
    Ok(())
}

/// One selected index: its read authority and the request its child
/// connection is admitted with.
#[derive(Clone)]
struct Member<A, C> {
    index: IndexDefinition,
    authority: A,
    sources: Vec<CatalogSource>,
    selection: C,
}

#[derive(Clone)]
struct Snapshot<A, C> {
    namespace: Incarnation,
    revision: CatalogRevision,
    resolved: ResolvedSelection,
    projects: Vec<QueryProject>,
    members: Vec<Member<A, C>>,
    identity: Sha256Digest,
    cursor_identity: Sha256Digest,
}

type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
type SelectionRequest = airk_catalog_control::catalog_authority::SelectionConnectRequest;
type OpenRequest = airk_catalog_control::catalog_authority::OpenConnectRequest;

/// A member's read authority: its fingerprint binds the child cache, the
/// combined identity and the member's source projection.
trait MemberAuthority: Clone + Send + Sync + 'static {
    fn member_fingerprint(&self) -> Result<Sha256Digest>;
}
impl MemberAuthority for SelectionReadAuthority {
    fn member_fingerprint(&self) -> Result<Sha256Digest> {
        self.fingerprint()
    }
}
impl MemberAuthority for OpenReadAuthority {
    fn member_fingerprint(&self) -> Result<Sha256Digest> {
        self.fingerprint()
    }
}

/// The final-delivery claim of one combined result.
struct Delivery<'a> {
    selected: &'a QuerySelection,
    scope_identity: Sha256Digest,
    result_digest: Sha256Digest,
    deadline: Instant,
}

/// The steps that depend on where a combined session's authority comes from.
trait Session: Send + Sync + 'static {
    type Authority: MemberAuthority;
    type Child: Clone + Send + Sync + 'static;
    /// `requested_scope.selection` in every failure body.
    fn requested(&self) -> Value;
    /// The frozen `(project_ids, index_ids)` an unnarrowed call reads.
    fn defaults(&self) -> (&[QueryProjectId], Option<&[IndexId]>);
    /// Explicit admitted authority for native Workbench validation/catalogs.
    fn workbench_basis(&self) -> airk_kernel::workbench::combined::AuthorityBasis {
        airk_kernel::workbench::combined::AuthorityBasis::Projects
    }
    /// The shape a call's selection must have: Projects, except for an
    /// open read, which names indexes only (U106(d)).
    fn check_query(&self, selection: &QuerySelection) -> Result<()> {
        selection.validate()
    }
    fn scope(&self) -> CombinedScope;
    /// The query-scope page's `mode` and `grant`.
    fn discovery_grant(&self) -> (&'static str, Value);
    fn snapshot_failure_code(&self, _error: &anyhow::Error) -> &'static str {
        "combined_scope_unavailable"
    }
    /// The current snapshot, refused unless it is still authorized.
    fn snapshot<'a>(
        &'a self,
        control: &'a Path,
        selected: &'a QuerySelection,
    ) -> Pending<'a, Snapshot<Self::Authority, Self::Child>> {
        self.snapshot_with_corpus_requirement(control, selected, false)
    }
    fn snapshot_with_corpus_requirement<'a>(
        &'a self,
        control: &'a Path,
        selected: &'a QuerySelection,
        require_whole_corpus: bool,
    ) -> Pending<'a, Snapshot<Self::Authority, Self::Child>>;
    /// A new child connection for one member.
    fn connect(
        &self,
        control: &Path,
        member: &Member<Self::Authority, Self::Child>,
    ) -> Result<Arc<crate::project_client::Backend>>;
    /// The native final-delivery receipt of one result.
    fn deliver<'a>(
        &'a self,
        control: &'a Path,
        instance: &'a tokio::sync::OnceCell<Incarnation>,
        delivery: Delivery<'a>,
    ) -> Pending<'a, CombinedDeliveryReceipt>;
}

/// Admits one selection member's child connection in process: the service's
/// `Management::connect_selection`, then `take_in_process` (§3.2 step 4).
/// Called for the first connect and every reconnect of that child.
pub type SelectionConnect =
    Arc<dyn Fn(SelectionRequest) -> crate::project_client::SelectionGrantFuture + Send + Sync>;

/// Issues a selection read's final delivery receipt in process for
/// `(selection, scope_identity, result_digest)`: the gate's clock at exactly
/// the selection's revision, an issue ticket and the nonce still live, under
/// one gate lock. It is the selection analogue of `ValidateCombinedDelivery`,
/// which no selection crosses a pipe for (F4).
pub type SelectionIssue = Arc<
    dyn Fn(&SelectionScopeRef, Sha256Digest, Sha256Digest) -> Result<CombinedDeliveryReceipt>
        + Send
        + Sync,
>;

/// An in-memory window/admin selection grant of several indexes, as the
/// owning plane resolved it. Its nonce reaches only the in-process admission
/// and gate calls; every body echoes the window selection and its scope
/// identity only (§3.2 step 5, N3).
pub struct SelectionScope {
    pub selection_ref: SelectionScopeRef,
    pub window_selection: WindowScopeSelection,
    pub connect: SelectionConnect,
    pub issue: SelectionIssue,
    pub log_setup_failure: crate::project_client::SetupFailureLog,
}

impl Session for SelectionScope {
    type Authority = SelectionReadAuthority;
    type Child = SelectionRequest;
    fn requested(&self) -> Value {
        json!({"window_scope_selection":self.window_selection,
            "scope_identity":self.selection_ref.scope_identity})
    }
    fn defaults(&self) -> (&[QueryProjectId], Option<&[IndexId]>) {
        (
            &self.window_selection.project_ids,
            Some(&self.window_selection.index_ids),
        )
    }
    fn scope(&self) -> CombinedScope {
        CombinedScope {
            project_ids: self.window_selection.project_ids.clone(),
            index_ids: Some(self.window_selection.index_ids.clone()),
            requested: self.requested(),
        }
    }
    fn discovery_grant(&self) -> (&'static str, Value) {
        ("selected_scope", Value::Null)
    }
    fn snapshot_failure_code(&self, error: &anyhow::Error) -> &'static str {
        // A window can pass its admission check just before the snapshot
        // loses the same grant. Keep that typed refusal at either boundary.
        if self.selection_ref.owner == airk_core::scoped_reads::SelectionOwnerKind::Window
            && error.is::<ScopeReadRefused>()
        {
            airk_core::agent_scope::SCOPE_UNAVAILABLE
        } else {
            "combined_scope_unavailable"
        }
    }
    fn snapshot_with_corpus_requirement<'a>(
        &'a self,
        control: &'a Path,
        selected: &'a QuerySelection,
        require_whole_corpus: bool,
    ) -> Pending<'a, Snapshot<SelectionReadAuthority, SelectionRequest>> {
        let (root, selection_ref, window, selected) = (
            control.to_path_buf(),
            self.selection_ref,
            self.window_selection.clone(),
            selected.clone(),
        );
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                read_selection_snapshot(
                    &root,
                    &selection_ref,
                    &window,
                    &selected,
                    require_whole_corpus,
                )
            })
            .await?
        })
    }
    fn connect(
        &self,
        control: &Path,
        member: &Member<SelectionReadAuthority, SelectionRequest>,
    ) -> Result<Arc<crate::project_client::Backend>> {
        let (connect, request) = (Arc::clone(&self.connect), member.selection.clone());
        crate::project_client::selection_tools(
            control.to_path_buf(),
            member.index.backing.binding,
            crate::project_client::SelectionSession {
                window_selection: member.selection.window_selection.clone(),
                scope_identity: self.selection_ref.scope_identity,
                index_id: member.index.id,
                connect: Arc::new(move || connect(request.clone())),
                log_setup_failure: Arc::clone(&self.log_setup_failure),
            },
        )
    }
    fn deliver<'a>(
        &'a self,
        control: &'a Path,
        _instance: &'a tokio::sync::OnceCell<Incarnation>,
        delivery: Delivery<'a>,
    ) -> Pending<'a, CombinedDeliveryReceipt> {
        Box::pin(deliver_in_process(
            self,
            control,
            &self.selection_ref,
            self.window_selection.namespace,
            &self.issue,
            delivery,
        ))
    }
}

/// Admits one open member's child connection in process: the service's
/// `Management::connect_open`, then `take_in_process`. Called for the first
/// connect and every reconnect of that child.
pub type OpenConnect =
    Arc<dyn Fn(OpenRequest) -> crate::project_client::SelectionGrantFuture + Send + Sync>;

/// An open agent read, frozen by the service at one catalog revision.
/// Direct indexes read whole. Other members use the same native membership
/// authority as window and Admin reads. Open leases keep their own identity.
pub struct OpenScope {
    pub selection_ref: SelectionScopeRef,
    pub namespace: Incarnation,
    pub scope: airk_core::agent_scope::ResolvedOpenScope,
    pub connect: OpenConnect,
    pub connect_selection: SelectionConnect,
    pub issue: SelectionIssue,
    pub log_setup_failure: crate::project_client::SetupFailureLog,
}

#[derive(Clone)]
enum OpenMemberAuthority {
    Direct(OpenReadAuthority),
    Membership(SelectionReadAuthority),
}
impl MemberAuthority for OpenMemberAuthority {
    fn member_fingerprint(&self) -> Result<Sha256Digest> {
        match self {
            Self::Direct(authority) => authority.fingerprint(),
            Self::Membership(authority) => authority.fingerprint(),
        }
    }
}

#[derive(Clone)]
enum OpenMemberRequest {
    Direct(OpenRequest),
    Membership(SelectionRequest),
}

impl Session for OpenScope {
    type Authority = OpenMemberAuthority;
    type Child = OpenMemberRequest;
    fn requested(&self) -> Value {
        let mut requested = json!({"open_scope":{"namespace":self.namespace,
            "catalog_revision":self.selection_ref.catalog_revision,
            "index_ids":self.scope.index_ids},
            "scope_identity":self.selection_ref.scope_identity});
        if !self.scope.project_ids.is_empty() {
            requested["open_scope"]["project_ids"] = json!(self.scope.project_ids);
        }
        requested
    }
    fn defaults(&self) -> (&[QueryProjectId], Option<&[IndexId]>) {
        (&self.scope.project_ids, Some(&self.scope.index_ids))
    }
    fn workbench_basis(&self) -> airk_kernel::workbench::combined::AuthorityBasis {
        use airk_kernel::workbench::combined::AuthorityBasis;
        if self.scope.project_ids.is_empty() {
            AuthorityBasis::OpenIndexes
        } else {
            AuthorityBasis::Projects
        }
    }
    fn check_query(&self, selection: &QuerySelection) -> Result<()> {
        if self.scope.project_ids.is_empty() {
            selection.validate_open()?;
            ensure!(
                selection.index_ids.as_deref() == Some(self.scope.index_ids.as_slice()),
                ScopeReadRefused
            );
        } else {
            selection.validate()?;
            ensure!(
                selection
                    .project_ids
                    .iter()
                    .all(|id| self.scope.project_ids.contains(id))
                    && selection
                        .index_ids
                        .as_ref()
                        .is_none_or(|ids| ids.iter().all(|id| self.scope.index_ids.contains(id))),
                ScopeReadRefused
            );
        }
        Ok(())
    }
    fn scope(&self) -> CombinedScope {
        CombinedScope {
            project_ids: self.scope.project_ids.clone(),
            index_ids: Some(self.scope.index_ids.clone()),
            requested: self.requested(),
        }
    }
    fn discovery_grant(&self) -> (&'static str, Value) {
        ("open_scope", Value::Null)
    }
    fn snapshot_with_corpus_requirement<'a>(
        &'a self,
        control: &'a Path,
        selected: &'a QuerySelection,
        require_whole_corpus: bool,
    ) -> Pending<'a, Snapshot<OpenMemberAuthority, OpenMemberRequest>> {
        let (root, selection_ref, namespace, scope, selected) = (
            control.to_path_buf(),
            self.selection_ref,
            self.namespace,
            self.scope.clone(),
            selected.clone(),
        );
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                read_open_snapshot(
                    &root,
                    &selection_ref,
                    namespace,
                    &scope,
                    &selected,
                    require_whole_corpus,
                )
            })
            .await?
        })
    }
    fn connect(
        &self,
        control: &Path,
        member: &Member<OpenMemberAuthority, OpenMemberRequest>,
    ) -> Result<Arc<crate::project_client::Backend>> {
        let (window_selection, connect): (_, crate::project_client::SelectionConnector) =
            match &member.selection {
                OpenMemberRequest::Direct(request) => {
                    let (connect, request) = (Arc::clone(&self.connect), request.clone());
                    (
                        WindowScopeSelection {
                            namespace: self.namespace,
                            expected_catalog_revision: self.selection_ref.catalog_revision,
                            index_ids: vec![member.index.id],
                            project_ids: Vec::new(),
                        },
                        Arc::new(move || connect(request.clone())),
                    )
                }
                OpenMemberRequest::Membership(request) => {
                    let (connect, request) = (Arc::clone(&self.connect_selection), request.clone());
                    (
                        request.window_selection.clone(),
                        Arc::new(move || connect(request.clone())),
                    )
                }
            };
        crate::project_client::selection_tools(
            control.to_path_buf(),
            member.index.backing.binding,
            crate::project_client::SelectionSession {
                window_selection,
                scope_identity: self.selection_ref.scope_identity,
                index_id: member.index.id,
                connect,
                log_setup_failure: Arc::clone(&self.log_setup_failure),
            },
        )
    }
    fn deliver<'a>(
        &'a self,
        control: &'a Path,
        _instance: &'a tokio::sync::OnceCell<Incarnation>,
        delivery: Delivery<'a>,
    ) -> Pending<'a, CombinedDeliveryReceipt> {
        Box::pin(deliver_in_process(
            self,
            control,
            &self.selection_ref,
            self.namespace,
            &self.issue,
            delivery,
        ))
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis().min(u64::MAX as u128) as u64)
}

/// The combined facade of an in-memory window/admin selection of more than
/// one index (selection authority spec §3.6), for the service's own M3
/// handler. The selection's current snapshot is checked first; every member connects through
/// `scope.connect` and every result is delivered through `scope.issue`.
pub async fn resolve_selection(
    control: PathBuf,
    scope: SelectionScope,
) -> Result<Arc<dyn RemoteTools>> {
    let backend = Backend {
        control: control.clone(),
        selection: scope,
        children: Mutex::new(BTreeMap::new()),
        closed: std::sync::atomic::AtomicBool::new(false),
        client: Mutex::new(airk_core::usage::ClientFamily::Cli),
        service_instance: tokio::sync::OnceCell::new(),
    };
    let defaults = backend.request_selection(&mut Map::new())?;
    backend.selection.snapshot(&control, &defaults).await?;
    Ok(crate::unified_mcp::with_runtime_readiness(
        None,
        control,
        Arc::new(backend),
    ))
}

/// Resolve the canonical catalog observation of an already admitted selection.
pub fn observe_selection(
    control: &Path,
    selection_ref: &SelectionScopeRef,
    window: &WindowScopeSelection,
) -> Result<ResolvedSelection> {
    let selected = QuerySelection {
        project_ids: window.project_ids.clone(),
        index_ids: Some(window.index_ids.clone()),
        member_availability: MemberAvailability::Require,
    };
    Ok(read_selection_snapshot(control, selection_ref, window, &selected, false)?.resolved)
}

/// The combined facade of a U105 open agent read of more than one whole
/// index, for the service's own M3 handler. Its current snapshot is checked
/// first; every member connects through `scope.connect` and every result is
/// delivered through `scope.issue`.
pub async fn resolve_open(control: PathBuf, scope: OpenScope) -> Result<Arc<dyn RemoteTools>> {
    let backend = Backend {
        control: control.clone(),
        selection: scope,
        children: Mutex::new(BTreeMap::new()),
        closed: std::sync::atomic::AtomicBool::new(false),
        client: Mutex::new(airk_core::usage::ClientFamily::Cli),
        service_instance: tokio::sync::OnceCell::new(),
    };
    let defaults = backend.request_selection(&mut Map::new())?;
    backend.selection.snapshot(&control, &defaults).await?;
    Ok(crate::unified_mcp::with_runtime_readiness(
        None,
        control,
        Arc::new(backend),
    ))
}

/// The combined facade over one session.
struct Backend<S> {
    control: PathBuf,
    selection: S,
    children: Mutex<BTreeMap<Sha256Digest, Arc<crate::project_client::Backend>>>,
    closed: std::sync::atomic::AtomicBool,
    client: Mutex<airk_core::usage::ClientFamily>,
    service_instance: tokio::sync::OnceCell<airk_core::identity::Incarnation>,
}

/// `requested` is the session's `requested_scope.selection` (`Session::requested`).
fn failure(code: &str, submitted: Option<bool>, requested: &Value) -> Value {
    let body = json!({"error":{"code":code,"retryable":false,"query_submitted":submitted,"query_replay_safe":false},"requested_scope":{"confirmed":false,"selection":requested}});
    json!({"content":[{"type":"text","text":body.to_string()}],"structuredContent":body,"isError":true})
}

impl<S: Session> Backend<S> {
    fn request_selection(&self, args: &mut Map<String, Value>) -> Result<QuerySelection> {
        ensure!(
            !args.contains_key("project"),
            "legacy project cannot select combined reads"
        );
        let projects = args.remove("project_ids");
        let indexes = args.remove("index_ids");
        ensure!(
            projects.is_some() || indexes.is_none(),
            "index_ids requires project_ids"
        );
        ensure!(
            projects.is_some() || !args.contains_key("member_availability"),
            "member_availability requires project_ids"
        );
        let explicit_projects = projects.is_some();
        let (default_projects, default_indexes) = self.selection.defaults();
        let project_ids = projects
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_else(|| default_projects.to_vec());
        let index_ids = indexes
            .map(serde_json::from_value)
            .transpose()?
            .or_else(|| {
                if explicit_projects {
                    None
                } else {
                    default_indexes.map(<[IndexId]>::to_vec)
                }
            });
        let member_availability = args
            .remove("member_availability")
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or(MemberAvailability::Report);
        let selection = QuerySelection {
            project_ids,
            index_ids,
            member_availability,
        };
        self.selection.check_query(&selection)?;
        Ok(selection)
    }

    fn child(
        &self,
        member: &Member<S::Authority, S::Child>,
    ) -> Result<Arc<crate::project_client::Backend>> {
        let fingerprint = member.authority.member_fingerprint()?;
        let mut children = self.children.lock().map_err(|_| ScopeReadRefused)?;
        if let Some(child) = children.get(&fingerprint) {
            return Ok(child.clone());
        }
        let child = self.selection.connect(&self.control, member)?;
        child.client(*self.client.lock().map_err(|_| ScopeReadRefused)?);
        // A bounded cache retains ordinary native channel pools. New request
        // combinations beyond it use an ephemeral pool, never evict live work.
        if children.len() < 128 {
            children.insert(fingerprint, child.clone());
        }
        Ok(child)
    }

    async fn discover(
        &self,
        args: Map<String, Value>,
        selected: &QuerySelection,
        before: Snapshot<S::Authority, S::Child>,
        deadline: Instant,
        observed_time: fn() -> u64,
    ) -> Result<Value> {
        use airk_mcp::combined::{QueryScopeArgs, QueryScopeView};
        let args = match serde_json::from_value::<QueryScopeArgs>(Value::Object(args)) {
            Ok(args) if args.validate().is_ok() => args,
            _ => {
                return Ok(failure(
                    "invalid_input",
                    Some(false),
                    &self.selection.requested(),
                ));
            }
        };
        if args.view == QueryScopeView::Recommendations {
            let selected_scope = airk_core::combined_reads::recommendations::select(
                &before.resolved,
                args.selection.as_ref(),
            )?;
            let indexes = before
                .members
                .iter()
                .map(|member| member.index.clone())
                .collect::<Vec<_>>();
            let mut body = airk_core::combined_reads::recommendations::project(
                &before.resolved,
                &selected_scope,
                &before.projects,
                &indexes,
                args.situation.unwrap_or_default(),
                observed_time(),
            )?;
            body["catalog_revision"] = json!(before.revision);
            body["scope_identity"] = json!(before.identity);
            body["source_boundaries"] = json!(before.members.iter().flat_map(|member| member.sources.iter().map(move |source| json!({"index_id":member.index.id,"source_root_id":source.id,"original_root":source.canonical_path,"aliases":source.aliases}))).collect::<Vec<_>>());
            body["instructions"] = airk_mcp::scope_instructions::generate(&selected_scope, &body)?;
            let after = self.selection.snapshot(&self.control, selected).await?;
            ensure!(
                before.identity == after.identity && before.revision == after.revision,
                ScopeReadRefused
            );
            airk_core::index_catalog::encoded_size(
                &body,
                args.max_bytes()
                    .saturating_sub(DELIVERY_OBSERVATION_RESERVE),
            )?;
            let result = self
                .finalize(selected, before.identity, native_envelope(body), deadline)
                .await?;
            airk_core::index_catalog::encoded_size(&canonical_body(&result), args.max_bytes())?;
            return Ok(result);
        }
        let page_bytes = args.max_bytes().saturating_sub(1024);
        let view = match args.view {
            QueryScopeView::Projects => "projects",
            QueryScopeView::Indexes => "indexes",
            QueryScopeView::Sources => "sources",
            QueryScopeView::Recommendations => unreachable!("handled above"),
        };
        let mut records = Vec::new();
        let include_watch = args.include_watch == Some(true);
        let mut watch_indexes = Vec::new();
        match args.view {
            QueryScopeView::Projects => {
                for project in &before.projects {
                    let permitted = before
                        .resolved
                        .members
                        .iter()
                        .filter(|member| member.project_ids().contains(&project.id))
                        .map(|member| member.index_id)
                        .collect::<Vec<_>>();
                    records.push(json!({"project_id":project.id,"name":project.name,"definition_revision":project.definition_revision,"scope_revision":project.scope_revision,"defaults_revision":project.defaults_revision,"default_indexes":project.default_indexes.iter().filter(|id|permitted.contains(id)).collect::<Vec<_>>(),"index_ids":permitted}));
                }
            }
            QueryScopeView::Indexes => {
                let project_id = args.project_id.ok_or(ScopeReadRefused)?;
                ensure!(
                    before.resolved.project_ids.contains(&project_id),
                    ScopeReadRefused
                );
                for member in &before.members {
                    let resolved = before
                        .resolved
                        .member(member.index.id)
                        .ok_or(ScopeReadRefused)?;
                    if let Some(membership) = resolved
                        .memberships
                        .iter()
                        .find(|item| item.membership.project_id == project_id)
                    {
                        if include_watch {
                            watch_indexes.push(member.index.id);
                        }
                        records.push(json!({"index_id":member.index.id,"name":member.index.name,"definition_revision":member.index.definition_revision,"source_revision":member.index.source_revision,"membership":membership,"default":before.projects.iter().find(|project|project.id==project_id).is_some_and(|project|project.default_indexes.contains(&member.index.id))}));
                    }
                }
            }
            QueryScopeView::Sources => {
                let project_id = args.project_id.ok_or(ScopeReadRefused)?;
                let index_id = args.index_id.ok_or(ScopeReadRefused)?;
                let member = before
                    .members
                    .iter()
                    .find(|member| member.index.id == index_id)
                    .ok_or(ScopeReadRefused)?;
                let resolved = before.resolved.member(index_id).ok_or(ScopeReadRefused)?;
                let membership = resolved
                    .memberships
                    .iter()
                    .find(|item| item.membership.project_id == project_id)
                    .ok_or(ScopeReadRefused)?;
                for source in &member.sources {
                    let scope = membership
                        .membership
                        .scope
                        .iter()
                        .filter(|atom| atom.source_root_id == source.id)
                        .collect::<Vec<_>>();
                    if !scope.is_empty() {
                        records.push(json!({"source_root_id":source.id,"index_id":index_id,"project_id":project_id,"original_root":source.canonical_path,"aliases":source.aliases,"scope":scope,"source_revision":membership.source_revision}));
                    }
                }
            }
            QueryScopeView::Recommendations => unreachable!("handled above"),
        }
        let identity = framed_digest(
            if include_watch {
                b"airk/query-scope-watch-page/1"
            } else {
                b"airk/query-scope-page/1"
            },
            &[&serde_json::to_vec(&(
                view,
                args.project_id,
                args.index_id,
                before.cursor_identity,
                before.revision,
                args.limit(),
                args.max_bytes(),
            ))?],
        );
        let offset = if let Some(cursor) = &args.cursor {
            let cursor: DiscoveryCursor = serde_json::from_str(cursor)?;
            ensure!(
                cursor.schema == 1 && cursor.identity == identity && cursor.offset < records.len(),
                "query_scope_cursor_expired"
            );
            cursor.offset
        } else {
            0
        };
        if include_watch && !watch_indexes.is_empty() {
            let end = watch_indexes.len().min(offset + args.limit());
            let indexes = watch_indexes[offset..end].to_vec();
            let project = args.project_id.ok_or(ScopeReadRefused)?;
            let (namespace, revision) = (before.namespace, before.revision);
            let control = self.control.clone();
            let states = tokio::task::spawn_blocking(move || {
                ServiceRegistry::with_saved_before(&control, Some(deadline), None, |registry| {
                    registry.catalog_index_watch_states(namespace, revision, project, &indexes)
                })
            })
            .await??;
            for (record, state) in records[offset..end].iter_mut().zip(states) {
                record["watch_state"] = json!(state);
            }
        }
        let mut page = Vec::new();
        let mut next = offset;
        let mut body;
        let (mode, grant) = self.selection.discovery_grant();
        loop {
            let cursor = if next < records.len() {
                Some(serde_json::to_string(&DiscoveryCursor {
                    schema: 1,
                    identity,
                    offset: next,
                })?)
            } else {
                None
            };
            body = json!({"schema":"airk.query-scope/1","mode":mode,"view":view,"grant":grant,"catalog_revision":before.revision,"scope_identity":before.identity,"selection":before.resolved.observation()?,"observed_unix_ms":observed_time(),"items":page,"count":records.len(),"count_precision":"exact_selected_scope","truncated":next<records.len(),"cursor":cursor});
            if next == records.len() || page.len() == args.limit() {
                break;
            }
            let mut candidate = body.clone();
            candidate["items"]
                .as_array_mut()
                .unwrap()
                .push(records[next].clone());
            if airk_core::index_catalog::encoded_size(&candidate, page_bytes).is_err() {
                break;
            }
            page.push(records[next].clone());
            next += 1;
        }
        ensure!(
            next > offset || records.is_empty(),
            "query_scope_reply_budget"
        );
        airk_core::index_catalog::encoded_size(&body, page_bytes)?;
        let after = self.selection.snapshot(&self.control, selected).await?;
        ensure!(
            before.identity == after.identity && before.revision == after.revision,
            ScopeReadRefused
        );
        let result = native_envelope(body);
        check_public_reply(&result)?;
        let result = self
            .finalize(selected, before.identity, result, deadline)
            .await?;
        airk_core::index_catalog::encoded_size(&canonical_body(&result), args.max_bytes())?;
        Ok(result)
    }

    async fn parse(
        &self,
        mut args: Map<String, Value>,
        selected: &QuerySelection,
        before: Snapshot<S::Authority, S::Child>,
        deadline: Instant,
        capacity: usize,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> Result<Value> {
        args.remove("response_mode");
        args.remove("include_status");
        let request = airk_core::workbench::decode_request(Value::Object(args))?;
        let seconds = request
            .budgets
            .as_ref()
            .map(|budget| budget.seconds)
            .or_else(|| request.plan.as_ref().map(|plan| plan.budgets.seconds))
            .unwrap_or(30)
            .min(30);
        let deadline = deadline.min(Instant::now() + Duration::from_secs(seconds));
        let result = airk_kernel::workbench::combined::execute_with_basis(
            request,
            selected.clone(),
            before.identity,
            self.selection.workbench_basis(),
            |tool, mut args| {
                if tool == "__airk_verify_projection" {
                    return self.verify_final_callback(
                        args,
                        selected.clone(),
                        before.clone(),
                        context.narrowed(deadline),
                    );
                }
                // Discovery's public input remains the closed singular schema. Its
                // plan callback receives the already validated captured selection
                // through this private adapter context, after plan validation.
                if matches!(tool.as_str(), "query_scope" | "airk_query_scope") {
                    args.insert("project_ids".into(), json!(selected.project_ids));
                    if let Some(indexes) = &selected.index_ids {
                        args.insert("index_ids".into(), json!(indexes));
                    }
                    args.insert(
                        "member_availability".into(),
                        json!(selected.member_availability),
                    );
                }
                self.dispatch(tool, args, true, capacity, context.narrowed(deadline))
            },
        )
        .await?;
        let after = self.selection.snapshot(&self.control, selected).await?;
        ensure!(before.identity == after.identity, ScopeReadRefused);
        let failed = result.status == "failed" || result.status == "requirements_unmet";
        let output_max_bytes = result.plan.output.max_bytes;
        let budget = ReplyBudget::Plan {
            max_bytes: output_max_bytes,
        };
        let body = serde_json::to_value(result)?;
        let result = json!({"content":[{"type":"text","text":body.to_string()}],"structuredContent":body,"isError":failed});
        check_public_reply_budget(&result, budget)?;
        let result = self
            .finalize_budget(selected, before.identity, result, deadline, budget)
            .await?;
        airk_core::index_catalog::encoded_size(&canonical_body(&result), output_max_bytes)
            .map_err(|_| airk_kernel::combined_reads::CombinedReplyBudget)?;
        Ok(result)
    }

    fn verify_final_callback(
        &self,
        mut args: Map<String, Value>,
        mut selected: QuerySelection,
        before: Snapshot<S::Authority, S::Child>,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            let mut requested = self.request_selection(&mut args)?;
            requested.project_ids.sort();
            selected.project_ids.sort();
            if let Some(indexes) = requested.index_ids.as_mut() {
                indexes.sort();
            }
            if let Some(indexes) = selected.index_ids.as_mut() {
                indexes.sort();
            }
            ensure!(
                requested == selected,
                "final verification cannot change the captured Project/index selection"
            );
            self.verify_projection(args, &selected, before, context)
                .await
        })
    }

    async fn verify_projection(
        &self,
        mut args: Map<String, Value>,
        _selected: &QuerySelection,
        before: Snapshot<S::Authority, S::Child>,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> Result<Value> {
        use airk_core::verification::{VerificationAllocation, VerificationControls};
        let started = Instant::now();
        let projection = args
            .remove("projection")
            .context("final combined projection required")?;
        let remaining = args
            .remove("remaining_deadline_ms")
            .map(serde_json::from_value::<u64>)
            .transpose()?
            .unwrap_or(2000);
        let receipt_bytes = args
            .remove("receipt_bytes_budget")
            .map(serde_json::from_value::<usize>)
            .transpose()?
            .unwrap_or(32768);
        ensure!(
            (1024..=32768).contains(&receipt_bytes),
            "invalid combined verification receipt allocation"
        );
        ensure!(
            args.keys().all(|key| key.starts_with("verification")),
            "unknown final verification control"
        );
        let controls: VerificationControls = serde_json::from_value(Value::Object(args))?;
        let budget = controls
            .resolve()?
            .context("final verification requires enabled controls")?;
        let deadline = started + Duration::from_millis(budget.deadline_ms.min(remaining));
        airk_core::index_catalog::encoded_size(&projection, 524288)?;
        let total = SharedBudgets {
            limit: before.members.len(),
            max_bytes: 65536,
            deadline_ms: 120000,
            verification_max_sources: budget.max_sources,
            verification_max_bytes: budget.max_bytes,
            verification_deadline_ms: budget.deadline_ms.min(remaining),
            limit_per_index: None,
        };
        let allocations = total.allocate(&before.resolved)?;
        let mut subsets = BTreeMap::<IndexId, MemberProjection>::new();
        collect_member_projections(&projection, "", &mut subsets, 0)?;
        if let Some(steps) = projection.get("steps").and_then(Value::as_array) {
            ensure!(
                steps.len() <= 72,
                "combined plan projection exceeds step bound"
            );
            for (offset, step) in steps.iter().enumerate() {
                if let Some(result) = step.get("result").filter(|result| !result.is_null()) {
                    collect_member_projections(
                        result,
                        &format!("/steps/{offset}/result"),
                        &mut subsets,
                        0,
                    )?;
                }
            }
        }
        if let Some(evidence) = projection.get("evidence").and_then(Value::as_array) {
            ensure!(
                evidence.len() <= 4096,
                "combined final evidence exceeds bound"
            );
            for (offset, record) in evidence.iter().enumerate() {
                let origin: airk_kernel::combined_reads::QualifiedOrigin = serde_json::from_value(
                    record
                        .get("origin")
                        .context("final evidence has no qualified origin")?
                        .clone(),
                )?;
                let index = origin.index_id;
                let member = before.resolved.member(index).ok_or(ScopeReadRefused)?;
                ensure!(
                    member.projects_for(origin.source_root_id, &origin.source_relative_path)?
                        == origin.project_ids,
                    ScopeReadRefused
                );
                let mut row = record.clone();
                row["publication"] = serde_json::to_value(&origin.publication)?;
                row.as_object_mut()
                    .ok_or(ScopeReadRefused)?
                    .remove("origin");
                let subset = subsets.entry(index).or_default();
                let position = subset.steps.len();
                subset.steps.push(json!({"result":row}));
                subset.bindings.push(json!({"member_pointer":format!("/steps/{position}/result"),"result_pointer":format!("/evidence/{offset}")}));
            }
        }
        ensure!(
            subsets
                .keys()
                .all(|id| before.resolved.member(*id).is_some()),
            ScopeReadRefused
        );
        let mut members = Vec::new();
        let mut failed = false;
        for (member, allocation) in before.members.iter().zip(allocations) {
            let Some(subset) = subsets.remove(&member.index.id) else {
                continue;
            };
            let remaining_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(u128::from(u64::MAX)) as u64;
            let allocation = VerificationAllocation {
                max_sources: allocation.verification_max_sources,
                max_bytes: allocation.verification_max_bytes,
                deadline_ms: allocation.verification_deadline_ms.min(remaining_ms),
            };
            let receipt_share = receipt_bytes / before.members.len();
            let Some(window) = verification_window(deadline, allocation.deadline_ms) else {
                failed = true;
                members.push(json!({"index_id":member.index.id,"outcome":"unqueried","cutoff":"verification_deadline_exhausted","result":{"steps":subset.steps,"error":{"code":"verification_deadline_exhausted","retryable":false,"verification_performed":false,"query_submitted":false,"query_replay_safe":false}},"reference_bindings":subset.bindings,"allocation":allocation}));
                continue;
            };
            if receipt_share < 1024 {
                failed = true;
                members.push(json!({"index_id":member.index.id,"result":{"error":{"code":"verification_receipt_budget_exhausted","retryable":false,"verification_performed":false}},"reference_bindings":subset.bindings,"allocation":allocation}));
                continue;
            }
            let child = self.child(member)?;
            let own = json!({"steps":subset.steps});
            let result = match tokio::time::timeout(
                window,
                child.call_native_with_context(
                    airk_core::native_reads::NativeRead::VerifyProjection {
                        value: own,
                        controls,
                        allocation: Some(allocation),
                        receipt_bytes_budget: Some(receipt_share),
                    },
                    context.narrowed(Instant::now() + window),
                ),
            )
            .await
            {
                Ok(Ok(result)) => result,
                Ok(Err(_)) | Err(_) => failure(
                    "member_verification_observation_unavailable",
                    None,
                    &self.selection.requested(),
                ),
            };
            failed |= result_failed(&result);
            members.push(json!({"index_id":member.index.id,"result":result,"reference_bindings":subset.bindings,"allocation":allocation}));
        }
        // This private callback never delivers evidence itself. The enclosing
        // parse result is checked by the native final-delivery gate; starting a
        // new metadata observation here could extend an exhausted deadline.
        let result = json!({"schema":"airk.combined-verification/1","scope_identity":before.identity,"members":members,"partial":failed,"error":if failed && budget.mode==airk_core::verification::VerificationMode::Require {Some(json!({"code":"member_verification_failed","retryable":false}))}else{None},"binding_basis":"member_pointer prefixes map canonical native receipt pointers to the final result projection"});
        airk_core::index_catalog::encoded_size(&result, receipt_bytes)
            .map_err(|_| airk_kernel::combined_reads::CombinedReplyBudget)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscoveryCursor {
    schema: u32,
    identity: Sha256Digest,
    offset: usize,
}

#[derive(Default)]
struct MemberProjection {
    steps: Vec<Value>,
    bindings: Vec<Value>,
}

fn collect_member_projections(
    value: &Value,
    pointer: &str,
    subsets: &mut BTreeMap<IndexId, MemberProjection>,
    depth: usize,
) -> Result<()> {
    ensure!(
        depth <= 4,
        "combined result nesting exceeds projection bound"
    );
    if let Some(rows) = value.as_array() {
        ensure!(rows.len() <= 12, "combined plan fanout exceeds bound");
        for (offset, row) in rows.iter().enumerate() {
            collect_member_projections(row, &format!("{pointer}/{offset}"), subsets, depth + 1)?;
        }
        return Ok(());
    }
    let (body, pointer) = if let Some(body) = value.get("structuredContent") {
        (body, format!("{pointer}/structuredContent"))
    } else {
        (value, pointer.to_owned())
    };
    if body.get("schema").and_then(Value::as_str) != Some("airk.combined-read/1") {
        return Ok(());
    }
    let members = body
        .get("members")
        .and_then(Value::as_array)
        .context("combined member projection missing")?;
    ensure!(
        members.len() <= 32,
        "combined member projection exceeds bound"
    );
    for (offset, member) in members.iter().enumerate() {
        let index: IndexId = serde_json::from_value(member["index_id"].clone())?;
        let Some(result) = member.get("result").filter(|result| !result.is_null()) else {
            continue;
        };
        // Failed reads can retain attempted evidence. Those returned references
        // still need explicit verification accounting; a failure flag cannot
        // silently remove them from the final projection's inventory.
        let own = canonical_body(
            &airk_core::combined_reads::shared_values::materialize_combined_member_result(
                body, index,
            )?,
        );
        ensure!(
            own.get("schema").and_then(Value::as_str) != Some("airk.combined-read/1"),
            "nested combined member projection refused"
        );
        let actual = format!(
            "{pointer}/members/{offset}/result{}",
            if result.get("structuredContent").is_some() {
                "/structuredContent"
            } else {
                ""
            }
        );
        let subset = subsets.entry(index).or_default();
        let position = subset.steps.len();
        subset.steps.push(json!({"result":own}));
        subset.bindings.push(
            json!({"member_pointer":format!("/steps/{position}/result"),"result_pointer":actual}),
        );
    }
    Ok(())
}

fn canonical_body(result: &Value) -> Value {
    if let Some(body) = result.get("structuredContent") {
        return body.clone();
    }
    if let Some(text) = result.pointer("/content/0/text").and_then(Value::as_str)
        && let Ok(body) = serde_json::from_str::<Value>(text)
    {
        return body;
    }
    result.clone()
}

fn publication_token(body: &Value) -> Option<&str> {
    body.pointer("/publication/token")
        .or_else(|| body.pointer("/read/publication/token"))
        .or_else(|| body.pointer("/evidence/publication/token"))
        .and_then(Value::as_str)
}

fn extend_observation_interval(body: &Value, from: &mut u64, to: &mut u64) {
    for pointer in [
        "/observed_unix_ms",
        "/observed_from_unix_ms",
        "/observed_to_unix_ms",
        "/source_verification/observed_from_unix_ms",
        "/source_verification/observed_to_unix_ms",
    ] {
        if let Some(observed) = body.pointer(pointer).and_then(Value::as_u64) {
            *from = (*from).min(observed);
            *to = (*to).max(observed);
        }
    }
}

fn result_failed(result: &Value) -> bool {
    result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || canonical_body(result)
            .get("error")
            .is_some_and(|error| !error.is_null())
}

fn native_envelope(body: Value) -> Value {
    if body.get("content").is_some() {
        return body;
    }
    let failed = body.get("error").is_some_and(|error| !error.is_null());
    json!({"content":[{"type":"text","text":body.to_string()}],"structuredContent":body,"isError":failed})
}

fn verification_uncertainty(
    result: &Value,
    mode: airk_core::verification::VerificationMode,
) -> Value {
    let mut body = canonical_body(result);
    body["source_verification_observation"] = json!({"state":"unavailable","error":{"code":"member_verification_observation_unavailable","retryable":false,"query_submitted":null,"query_replay_safe":false},"requested_mode":mode});
    if mode == airk_core::verification::VerificationMode::Require {
        body["error"] = json!({"code":"verification_observation_unavailable","retryable":false,"query_replay_safe":false});
    }
    native_envelope(body)
}

fn verification_window(deadline: Instant, allocated_ms: u64) -> Option<Duration> {
    let window = deadline
        .saturating_duration_since(Instant::now())
        .min(Duration::from_millis(allocated_ms));
    (!window.is_zero()).then_some(window)
}

fn verification_not_submitted(
    result: &Value,
    mode: airk_core::verification::VerificationMode,
) -> Value {
    let mut body = canonical_body(result);
    body["source_verification_observation"] = json!({"state":"not_submitted","error":{"code":"verification_deadline_exhausted","retryable":false,"query_submitted":false,"verification_performed":false,"query_replay_safe":false},"requested_mode":mode});
    if mode == airk_core::verification::VerificationMode::Require {
        body["error"] = json!({"code":"verification_deadline_exhausted","retryable":false,"query_submitted":false,"verification_performed":false,"query_replay_safe":false});
    }
    native_envelope(body)
}

/// Member reads of one combined read while the member's publication keeps
/// moving under the same authority (change-log entry 67).
const MEMBER_PUBLICATION_ATTEMPTS: usize = 3;

/// The member's source projection was refused because a newer publication
/// replaced the member's evidence publication under the same authority: the
/// native read's typed `publication_busy` (change-log entry 67).
fn projection_publication_moved(projection: &Value) -> bool {
    let body = canonical_body(projection);
    body.get("code").and_then(Value::as_str) == Some("publication_busy")
        || body.pointer("/error/code").and_then(Value::as_str) == Some("publication_busy")
}

/// A read-only member whose publication kept moving through every read:
/// the retryable `publication_busy` of the whole read.
fn publication_busy_failure(result: &Value) -> Value {
    let mut body = canonical_body(result);
    body["error"] = json!({"code":"publication_busy","retryable":true,"retry_after_ms":25,
        "action":"repeat_same_request","query_submitted":true,"query_replay_safe":true});
    native_envelope(body)
}

fn source_projection_failure(result: &Value, observation: Option<Value>) -> Value {
    let mut body = canonical_body(result);
    body["source_projection_observation"]=observation.unwrap_or_else(||json!({"error":{"code":"source_projection_observation_unavailable","retryable":false,"query_submitted":null,"query_replay_safe":false}}));
    body["error"] = json!({"code":"source_projection_expired","retryable":false,"query_submitted":true,"query_replay_safe":false});
    native_envelope(body)
}

impl<S: Session> RemoteTools for Backend<S> {
    fn combined_scope(&self) -> Option<CombinedScope> {
        Some(self.selection.scope())
    }
    fn local_help(&self) -> bool {
        false
    }
    fn catalog(&self) -> Vec<airk_mcp::remote::Tool> {
        airk_mcp::combined::catalog()
    }
    fn query_concurrency(&self) -> usize {
        airk_host::service_resource_policy::query_concurrency(&self.control)
    }
    fn client(&self, client: airk_core::usage::ClientFamily) {
        if let Ok(mut current) = self.client.lock() {
            *current = client;
        }
        if let Ok(children) = self.children.lock() {
            for child in children.values() {
                child.client(client);
            }
        }
    }
    fn close(&self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        if let Ok(children) = self.children.lock() {
            for child in children.values() {
                child.close();
            }
        }
    }
    fn shutdown(&self) -> airk_mcp::remote::ReadyFuture<'_> {
        Box::pin(async move {
            self.close();
            let children = self
                .children
                .lock()
                .map_err(|_| ScopeReadRefused)?
                .values()
                .cloned()
                .collect::<Vec<_>>();
            for child in children {
                child.shutdown().await?;
            }
            Ok(())
        })
    }
    fn call(&self, tool: String, args: Map<String, Value>) -> RemoteFuture<'_> {
        let context =
            airk_mcp::read_attempt::ReadAttemptContext::for_tool(&tool, Default::default());
        self.dispatch(tool, args, false, self.query_concurrency(), context)
    }
    fn call_with_capacity(
        &self,
        tool: String,
        args: Map<String, Value>,
        capacity: usize,
    ) -> RemoteFuture<'_> {
        let context =
            airk_mcp::read_attempt::ReadAttemptContext::for_tool(&tool, Default::default());
        self.dispatch(tool, args, false, capacity, context)
    }
    fn call_with_read_context(
        &self,
        tool: String,
        args: Map<String, Value>,
        capacity: usize,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> RemoteFuture<'_> {
        self.dispatch(tool, args, false, capacity, context)
    }
}

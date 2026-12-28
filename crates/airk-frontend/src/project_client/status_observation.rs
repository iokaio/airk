// SPDX-License-Identifier: Apache-2.0
//! One frontend-owned scalar observation; never an evidence-query replay queue.
use super::*;
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::registry::{SavedReadCancel, SavedScopeExpired};
use anyhow::Context;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
type Shared = std::result::Result<Arc<Snapshot>, Arc<anyhow::Error>>;
pub(crate) struct StatusRequest {
    pub root: PathBuf,
    pub project: ProjectBinding,
    pub args: serde_json::Map<String, serde_json::Value>,
    pub source: Option<SourceFence>,
    pub expires: Option<Instant>,
    pub client: airk_core::usage::ClientFamily,
    pub context: airk_mcp::read_attempt::ReadAttemptContext,
}
#[derive(Debug)]
struct ObservationFailure(Arc<anyhow::Error>);
impl std::fmt::Display for ObservationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
impl std::error::Error for ObservationFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let original: &(dyn std::error::Error + Send + Sync) = self.0.as_ref().as_ref();
        original.source()
    }
}

#[derive(Clone, PartialEq)]
struct Key {
    project: ProjectBinding,
    source: Option<SourceFence>,
    expires: Option<Instant>,
    args: serde_json::Value,
}
struct Snapshot {
    authority: u64,
    options: serde_json::Value,
    scope: CacheScope,
    epoch: u64,
    result: serde_json::Value,
    cached: Option<CachedStatus>,
    submitted: bool,
    reused: bool,
    receipt: airk_mcp::response::StatusReceipt,
}
/// Whether a later request may be answered with this status. One that says
/// `current` describes its own moment only, and one that omits the state may
/// stand for a `current` that the client was told before.
fn repeatable(status: &CachedStatus) -> bool {
    status.body["freshness"]["state"]
        .as_str()
        .is_some_and(|state| state != "current")
}
fn cached_status_without_live_counts(mut cached: CachedStatus) -> CachedStatus {
    if let Some(object) = cached.body.as_object_mut() {
        object.remove("vector_counts");
    }
    cached
}
struct Attempt {
    key: Key,
    result: tokio::sync::watch::Receiver<Option<Shared>>,
    task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    joined: Mutex<Option<std::result::Result<(), Arc<anyhow::Error>>>>,
    failure: tokio::sync::OnceCell<Shared>,
}
#[derive(Default)]
enum State {
    #[default]
    Idle,
    Running(Arc<Attempt>),
    Closed,
}
// A permit covers exactly one immediately following request, never the pipeline.
// The retained observer owns its completion; it is not a durable service receipt.
pub(super) struct OperationPermit<'a> {
    _owner: std::marker::PhantomData<&'a StatusOwner>,
}
#[derive(Clone, Copy)]
pub(super) struct RequestTicket {
    pub(super) scope: Option<CacheScope>,
    pub(super) authority: u64,
    pub(super) scalar_epoch: u64,
    pub(super) receipt: airk_mcp::response::StatusReceipt,
    initial_authority: bool,
    project: ProjectBinding,
    expires: Option<Instant>,
}
#[derive(Default)]
struct WorkerAuthority {
    generation: u64,
    known: Option<(
        airk_core::identity::Incarnation,
        airk_core::service::WorkerIdentity,
    )>,
}
#[derive(Debug)]
pub(super) struct RetiredRequest;
impl std::fmt::Display for RetiredRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("frontend observation retired before query submission")
    }
}
impl std::error::Error for RetiredRequest {}
pub(crate) struct StatusOwner {
    closed: AtomicBool,
    closed_notification: tokio::sync::Notify,
    epoch: AtomicU64,
    state: tokio::sync::Mutex<State>,
    scope: Mutex<Option<CacheScope>>,
    authority: Mutex<WorkerAuthority>,
    cache: Mutex<Option<Arc<Snapshot>>>,
    scope_worker: tokio::sync::Mutex<Option<tokio::task::JoinHandle<Result<Option<CacheScope>>>>>,
    receipt: Mutex<airk_mcp::response::StatusReceipt>,
    connection: tokio::sync::Mutex<Option<(CacheScope, Connection)>>,
}
impl Default for StatusOwner {
    fn default() -> Self {
        Self {
            closed: AtomicBool::new(false),
            closed_notification: tokio::sync::Notify::new(),
            epoch: AtomicU64::new(0),
            state: Default::default(),
            scope: Mutex::new(None),
            authority: Default::default(),
            cache: Mutex::new(None),
            scope_worker: Default::default(),
            receipt: Default::default(),
            connection: Default::default(),
        }
    }
}
impl Drop for StatusOwner {
    fn drop(&mut self) {
        self.close();
    }
}
impl Attempt {
    async fn join(&self) -> Result<()> {
        let mut slot = self.task.lock().await;
        let remembered = self
            .joined
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let result = if let Some(result) = remembered {
            result
        } else {
            let result = if let Some(task) = slot.as_mut() {
                task.await
                    .context("owned status observer failed")
                    .map_err(Arc::new)
            } else {
                Ok(())
            };
            // Publish the actual outcome before any subsequent cancelable await.
            *self.joined.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.clone());
            *slot = None;
            result
        };
        result.map_err(|error| anyhow::Error::new(ObservationFailure(error)))
    }
    async fn failed(&self, owner: &StatusOwner) -> Shared {
        self.failure
            .get_or_init(|| async {
                let cause = self.join().await.err().unwrap_or_else(|| {
                    anyhow::anyhow!("owned status observer ended without result")
                });
                if let Err(error) = owner.drain_scope().await {
                    return Err(Arc::new(
                        cause.context(format!("status scope drain also failed: {error:#}")),
                    ));
                }
                Err(Arc::new(cause))
            })
            .await
            .clone()
    }
}
impl StatusOwner {
    pub(super) fn accepting(&self) -> Result<()> {
        ensure!(!self.closed.load(Ordering::Acquire), "status owner closed");
        Ok(())
    }
    pub(super) fn admit_request(&self) -> Result<OperationPermit<'_>> {
        // A successful RMW linearizes this exact request against close without
        // holding a mutex across I/O. Accepted-before-close work may drain.
        self.closed
            .compare_exchange(false, false, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| anyhow::anyhow!("status owner closed"))?;
        Ok(OperationPermit {
            _owner: std::marker::PhantomData,
        })
    }
    fn namespace(scope: Option<CacheScope>) -> Option<airk_core::identity::Incarnation> {
        scope.map(|scope| match scope {
            CacheScope::Pinned(namespace) => namespace,
            CacheScope::Source(fence) | CacheScope::Registered(fence) => fence.namespace,
            CacheScope::Scoped { namespace, .. } => namespace,
        })
    }
    fn project(scope: Option<CacheScope>) -> Option<ProjectBinding> {
        match scope {
            Some(CacheScope::Source(fence) | CacheScope::Registered(fence)) => Some(fence.project),
            Some(CacheScope::Scoped { project, .. }) => Some(project),
            _ => None,
        }
    }
    fn minimum(scope: Option<CacheScope>) -> u64 {
        match scope {
            Some(CacheScope::Source(fence) | CacheScope::Registered(fence)) => {
                fence.fencing_generation
            }
            _ => 0,
        }
    }
    fn scope_domain_same(left: Option<CacheScope>, right: Option<CacheScope>) -> bool {
        if matches!(left, Some(CacheScope::Scoped { .. }))
            || matches!(right, Some(CacheScope::Scoped { .. }))
        {
            return left == right;
        }
        Self::namespace(left) == Self::namespace(right)
            && Self::project(left) == Self::project(right)
    }
    pub(super) fn request_ticket(
        &self,
        project: ProjectBinding,
        expires: Option<Instant>,
    ) -> RequestTicket {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        RequestTicket {
            scope: *scope,
            authority: authority.generation,
            scalar_epoch: self.epoch.load(Ordering::Acquire),
            receipt: self.receipt(),
            initial_authority: authority.known.is_none(),
            project,
            expires,
        }
    }
    pub(super) fn ticket_scope_current(&self, ticket: &RequestTicket) -> bool {
        !self.closed.load(Ordering::Acquire)
            && ticket.expires.is_none_or(|until| Instant::now() < until)
            && *self.scope.lock().unwrap_or_else(|e| e.into_inner()) == ticket.scope
    }
    /// Decide one setup step under the scope and authority locks its caller
    /// holds. Returns the authority generation that the step may use.
    fn setup_authority(
        &self,
        scope: Option<CacheScope>,
        authority: &WorkerAuthority,
        ticket: &RequestTicket,
    ) -> Result<u64> {
        if self.closed.load(Ordering::Acquire)
            || ticket.expires.is_some_and(|until| Instant::now() >= until)
            || scope != ticket.scope
        {
            return Err(RetiredRequest.into());
        }
        // Simultaneous cold calls can capture tickets before the first grant
        // establishes ANY worker authority. They may join exactly that first
        // binding at any later setup step. A previously known worker, a second
        // replacement, changed scope or expired ticket cannot be promoted.
        let first_binding = ticket.initial_authority
            && ticket.authority.checked_add(1) == Some(authority.generation)
            && authority.known.is_some();
        if authority.generation == ticket.authority || first_binding {
            Ok(authority.generation)
        } else {
            Err(RetiredRequest.into())
        }
    }
    pub(super) fn after_evidence_wait(&self, ticket: RequestTicket) -> Result<RequestTicket> {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        let generation = self.setup_authority(*scope, &authority, &ticket)?;
        if generation == ticket.authority {
            return Ok(ticket);
        }
        Ok(RequestTicket {
            authority: generation,
            scalar_epoch: self.epoch.load(Ordering::Acquire),
            receipt: self.receipt(),
            initial_authority: false,
            ..ticket
        })
    }
    /// Admit one setup request that submits no query: Health, Connect or an
    /// in-process selection grant. Joining the first binding and admission are
    /// one decision, so a first authentication cannot fall between them. The
    /// query itself needs `admit_ticket` with the authenticated ticket.
    pub(super) fn admit_setup(&self, ticket: &RequestTicket) -> Result<OperationPermit<'_>> {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        self.setup_authority(*scope, &authority, ticket)?;
        self.admit_request().map_err(|_| RetiredRequest.into())
    }
    pub(super) fn ticket_current(&self, ticket: &RequestTicket) -> bool {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        !self.closed.load(Ordering::Acquire)
            && ticket.expires.is_none_or(|until| Instant::now() < until)
            && *scope == ticket.scope
            && authority.generation == ticket.authority
    }
    pub(super) fn admit_ticket(&self, ticket: &RequestTicket) -> Result<OperationPermit<'_>> {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        if *scope != ticket.scope
            || authority.generation != ticket.authority
            || ticket.expires.is_some_and(|until| Instant::now() >= until)
        {
            return Err(RetiredRequest.into());
        }
        self.closed
            .compare_exchange(false, false, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| RetiredRequest)?;
        Ok(OperationPermit {
            _owner: std::marker::PhantomData,
        })
    }
    pub(super) fn transport_reusable(
        &self,
        ticket: &RequestTicket,
        bound: Option<CacheScope>,
        connection: &Connection,
    ) -> bool {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        if self.closed.load(Ordering::Acquire)
            || ticket.expires.is_some_and(|until| Instant::now() >= until)
            || *scope != ticket.scope
            || authority.generation != ticket.authority
            || !Self::scope_domain_same(bound, *scope)
            || connection.identity.project != ticket.project
            || !match *scope {
                Some(CacheScope::Source(fence) | CacheScope::Registered(fence)) => {
                    connection.reusable_for_source(fence, Instant::now())
                }
                _ => connection.reusable(Instant::now()),
            }
        {
            return false;
        }
        authority.known.is_none_or(|(namespace, identity)| {
            Some(namespace) == Self::namespace(*scope) && identity == connection.identity
        })
    }
    pub(super) fn authenticated_worker(
        &self,
        ticket: RequestTicket,
        identity: airk_core::service::WorkerIdentity,
    ) -> Result<RequestTicket> {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let mut authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        if self.closed.load(Ordering::Acquire)
            || ticket.expires.is_some_and(|until| Instant::now() >= until)
            || *scope != ticket.scope
            || identity.project != ticket.project
            || Self::project(*scope).is_some_and(|project| project != identity.project)
            || identity.fencing_generation < Self::minimum(*scope)
        {
            return Err(RetiredRequest.into());
        }
        let Some(namespace) = Self::namespace(*scope) else {
            return Ok(ticket);
        };
        let changed = match authority.known {
            None => true,
            Some((known_namespace, known)) => {
                if known_namespace != namespace
                    || known.project != identity.project
                    || identity.fencing_generation < known.fencing_generation
                    || identity.fencing_generation == known.fencing_generation && identity != known
                {
                    return Err(RetiredRequest.into());
                }
                identity != known
            }
        };
        if changed {
            authority.generation = authority.generation.checked_add(1).ok_or(RetiredRequest)?;
            authority.known = Some((namespace, identity));
            self.invalidate();
            *self.receipt.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        }
        if changed || authority.generation != ticket.authority {
            Ok(RequestTicket {
                scope: *scope,
                authority: authority.generation,
                scalar_epoch: self.epoch.load(Ordering::Acquire),
                receipt: Default::default(),
                initial_authority: false,
                project: ticket.project,
                expires: ticket.expires,
            })
        } else {
            Ok(ticket)
        }
    }
    fn retire_domain(&self, old: Option<CacheScope>, new: Option<CacheScope>) {
        if !Self::scope_domain_same(old, new) {
            let mut authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
            authority.known = None;
            if let Some(next) = authority.generation.checked_add(1) {
                authority.generation = next;
            } else {
                self.closed.store(true, Ordering::Release);
            }
        }
    }
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.closed_notification.notify_waiters();
        self.invalidate();
    }
    pub(super) async fn when_closed(&self) {
        let notified = self.closed_notification.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !self.closed.load(Ordering::Acquire) {
            notified.await;
        }
    }
    pub(crate) fn invalidate(&self) {
        if self
            .epoch
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                value.checked_add(1)
            })
            .is_err()
        {
            self.closed.store(true, Ordering::Release);
        }
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    #[cfg(test)]
    pub(crate) fn source_scope(&self, fence: SourceFence) {
        self.set_scope(CacheScope::Source(fence));
    }
    pub(super) fn scoped_scope(
        &self,
        namespace: airk_core::identity::Incarnation,
        project: ProjectBinding,
        selection: airk_core::identity::Sha256Digest,
    ) {
        self.set_scope(CacheScope::Scoped {
            namespace,
            project,
            selection,
        });
    }
    fn set_scope(&self, scope: CacheScope) {
        let mut current = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        if *current != Some(scope) {
            self.retire_domain(*current, Some(scope));
            self.invalidate();
            *current = Some(scope);
            *self.receipt.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        }
    }
    #[cfg(test)]
    pub(super) fn cache_empty(&self) -> bool {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
    }
    #[cfg(test)]
    pub(super) async fn channel_empty(&self) -> bool {
        self.connection.lock().await.is_none()
    }
    #[cfg(test)]
    pub(super) fn expire_channel(&self) {
        self.connection
            .try_lock()
            .expect("idle test channel")
            .as_mut()
            .expect("retained channel")
            .1
            .authorized_until = Instant::now();
    }
    pub(crate) fn receipt(&self) -> airk_mcp::response::StatusReceipt {
        *self.receipt.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn observed_receipt(&self, value: airk_mcp::response::StatusReceipt) {
        *self.receipt.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }
    pub(super) fn receipt_fence(
        &self,
    ) -> (Option<CacheScope>, u64, airk_mcp::response::StatusReceipt) {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        (*scope, self.epoch.load(Ordering::Acquire), self.receipt())
    }
    pub(super) fn adopt_receipt(
        &self,
        fence: (Option<CacheScope>, u64, airk_mcp::response::StatusReceipt),
        receipt: airk_mcp::response::StatusReceipt,
    ) {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        if !self.closed.load(Ordering::Acquire)
            && *scope == fence.0
            && self.epoch.load(Ordering::Acquire) == fence.1
        {
            self.observed_receipt(receipt);
        }
    }
    // A lookup completion cannot relabel a scope/receipt installed while it waited.
    fn install_pinned_scope(
        &self,
        before: (Option<CacheScope>, u64, airk_mcp::response::StatusReceipt),
        new: CacheScope,
    ) -> bool {
        let mut scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        if *scope == Some(new) {
            return true;
        }
        if *scope != before.0 || self.epoch.load(Ordering::Acquire) != before.1 {
            return false;
        }
        self.retire_domain(*scope, Some(new));
        self.invalidate();
        *scope = Some(new);
        *self.receipt.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        true
    }
    pub(super) async fn bind_initial_pinned_scope(
        &self,
        root: PathBuf,
        project: ProjectBinding,
        context: &ReadAttemptContext,
    ) -> Result<()> {
        let before = self.receipt_fence();
        if before.0.is_none()
            && let Some(scope) = self.pinned_scope(root, project, context).await?
        {
            self.install_pinned_scope(before, scope);
        }
        Ok(())
    }
    async fn pinned_scope(
        &self,
        root: PathBuf,
        project: ProjectBinding,
        context: &ReadAttemptContext,
    ) -> Result<Option<CacheScope>> {
        let mut slot = self.scope_worker.lock().await;
        if let Some(previous) = slot.as_mut() {
            let result = previous.await;
            *slot = None;
            drop(result?);
        }
        let _scope_request = self.admit_request()?;
        let deadline = context.deadline();
        ensure!(
            Instant::now() < deadline && !context.cancellation().is_cancelled(),
            SavedScopeExpired
        );
        let cancel = SavedReadCancel::default();
        let flag = cancel.flag();
        let task = slot.insert(tokio::task::spawn_blocking(move || {
            status_scope(&root, project, Some(deadline), Some(flag))
        }));
        // On cancellation the slot still owns the worker for a later drain.
        let result = tokio::select! {
            biased;
            _ = context.cancellation().cancelled() => return Err(SavedScopeExpired.into()),
            _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => {
                return Err(SavedScopeExpired.into());
            }
            result = task => result.context("status scope worker failed"),
        };
        *slot = None;
        result?
    }
    async fn drain_scope(&self) -> Result<()> {
        let mut slot = self.scope_worker.lock().await;
        if let Some(worker) = slot.as_mut() {
            let result = worker.await;
            *slot = None;
            drop(result?);
        }
        Ok(())
    }
    fn reply(
        &self,
        snapshot: &Snapshot,
        source_expires: Option<Instant>,
        hit: bool,
    ) -> Result<serde_json::Value> {
        ensure!(!self.closed.load(Ordering::Acquire), "status owner closed");
        let current = self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let authority = self.authority.lock().unwrap_or_else(|e| e.into_inner());
        if *current != Some(snapshot.scope)
            || authority.generation != snapshot.authority
            || source_expires.is_some_and(|until| Instant::now() >= until)
            || snapshot.cached.as_ref().is_some_and(|cached| {
                Instant::now().saturating_duration_since(cached.captured) >= Duration::from_secs(5)
            })
        {
            return Ok(if snapshot.submitted && !hit {
                superseded()
            } else {
                source_scope_superseded()
            });
        }
        let superseded = self.epoch.load(Ordering::Acquire) != snapshot.epoch;
        if superseded && (!snapshot.submitted || hit) {
            return Ok(source_scope_superseded());
        }
        let result = snapshot
            .cached
            .as_ref()
            .and_then(|cached| cached.reply(snapshot.scope, Instant::now(), hit))
            .unwrap_or_else(|| snapshot.result.clone());
        if superseded {
            // A scalar invalidation does not invalidate this completed query's
            // evidence. Keep its original publication/age without acknowledging
            // an obsolete receipt or repopulating the current cache.
            if result["isError"] == true {
                return Ok(result);
            }
            let mut body: serde_json::Value = serde_json::from_str(
                result["content"][0]["text"]
                    .as_str()
                    .context("status observation body missing")?,
            )?;
            if let Some(object) = body.as_object_mut() {
                object.remove("vector_counts");
            }
            body["status_observation"] = serde_json::json!({
                "superseded": true,
                "reason": "scalar_invalidation",
                "message": "Status changed during this observation; the returned snapshot retains its original publication and observation time."
            });
            return Ok(airk_mcp::unified::success(body));
        }
        // Only a live caller observing a completed reply advances this frontend
        // receipt. Background completion after caller timeout never acknowledges it.
        self.observed_receipt(snapshot.receipt);
        Ok(result)
    }
    #[cfg(test)]
    pub(crate) async fn status(
        self: &Arc<Self>,
        root: PathBuf,
        project: ProjectBinding,
        args: serde_json::Map<String, serde_json::Value>,
        source: Option<SourceFence>,
        expires: Option<Instant>,
        client: airk_core::usage::ClientFamily,
    ) -> Result<serde_json::Value> {
        self.status_with_read_context(StatusRequest {
            root,
            project,
            args,
            source,
            expires,
            client,
            context: airk_mcp::read_attempt::ReadAttemptContext::new(
                expires.unwrap_or_else(|| Instant::now() + Duration::from_secs(125)),
                Default::default(),
            ),
        })
        .await
    }
    pub(crate) async fn status_with_read_context(
        self: &Arc<Self>,
        request: StatusRequest,
    ) -> Result<serde_json::Value> {
        let StatusRequest {
            root,
            project,
            args,
            source,
            expires,
            client,
            context,
        } = request;
        ensure!(!self.closed.load(Ordering::Acquire), "status owner closed");
        if let Some(fence) = source
            && *self.scope.lock().unwrap_or_else(|e| e.into_inner())
                != Some(CacheScope::Source(fence))
        {
            return Ok(source_scope_superseded());
        }
        let original_ticket = self.request_ticket(project, expires);
        let key = Key {
            project,
            source,
            expires,
            args: serde_json::Value::Object(args.clone()),
        };
        if let Some(fence) = source {
            let cached = self.cache.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(cached) = cached.filter(|cached| {
                cached.scope == CacheScope::Source(fence)
                    && cached.options == key.args
                    && cached.cached.as_ref().is_some_and(|snapshot| {
                        snapshot.scope == cached.scope
                            && Instant::now().saturating_duration_since(snapshot.captured)
                                < Duration::from_secs(5)
                    })
            }) {
                return self.reply(&cached, expires, true);
            }
        }
        self.observe(key, expires, move |owner| async move {
            owner
                .materialize(root, args, source, client, original_ticket, context)
                .await
        })
        .await
    }
    // Shared owner path. The private producer seam allows real IPC ownership
    // fixtures without constructing a second service broker in each unit test.
    async fn observe<F, Fut>(
        self: &Arc<Self>,
        key: Key,
        expires: Option<Instant>,
        produce: F,
    ) -> Result<serde_json::Value>
    where
        F: FnOnce(Arc<Self>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Snapshot>> + Send + 'static,
    {
        let attempt = loop {
            let mut state = self.state.lock().await;
            ensure!(!self.closed.load(Ordering::Acquire), "status owner closed");
            match &*state {
                State::Closed => anyhow::bail!("status owner closed"),
                State::Running(attempt) if attempt.result.borrow().is_some() => {
                    let joined = attempt.join().await;
                    *state = State::Idle;
                    joined?;
                    continue;
                }
                State::Running(attempt) => {
                    if attempt.key != key {
                        return Ok(busy());
                    }
                    break attempt.clone();
                }
                State::Idle => {
                    let (sender, result) = tokio::sync::watch::channel(None);
                    let attempt = Arc::new(Attempt {
                        key: key.clone(),
                        result,
                        task: Default::default(),
                        joined: Default::default(),
                        failure: Default::default(),
                    });
                    let owner = self.clone();
                    let keep = attempt.clone();
                    let task = tokio::spawn(async move {
                        let _keep = keep;
                        let result = produce(owner).await.map(Arc::new).map_err(Arc::new);
                        let _ = sender.send_replace(Some(result));
                    });
                    *attempt.task.try_lock().expect("new status task slot") = Some(task);
                    *state = State::Running(attempt.clone());
                    break attempt;
                }
            }
        };
        let mut ticket = attempt.result.clone();
        let result = loop {
            if let Some(result) = ticket.borrow_and_update().clone() {
                break result;
            }
            if ticket.changed().await.is_err() {
                break attempt.failed(self).await;
            }
        };
        {
            let mut state = self.state.lock().await;
            if matches!(&*state,State::Running(current) if Arc::ptr_eq(current,&attempt)) {
                let joined = attempt.join().await;
                *state = State::Idle;
                // The shared failure below retains the actual cohort cause.
                // A successful published outcome still cannot hide a driver panic.
                if result.is_ok() {
                    joined?;
                }
            }
        }
        match result {
            Ok(snapshot) => self.reply(&snapshot, expires, snapshot.reused),
            Err(error)
                if error.is::<RetiredRequest>()
                    || airk_store::service::registry::source_scope_retryable(&error) =>
            {
                Ok(source_scope_superseded())
            }
            Err(error) => match airk_mcp::response::typed_error_result(error.as_ref()) {
                // Project the original typed cause before sharing hides its
                // downcast identity. No accepted query is replayed.
                Some(result) => Ok(serde_json::to_value(result)?),
                None => Err(anyhow::Error::new(ObservationFailure(error))
                    .context("status observation failed")),
            },
        }
    }
    async fn materialize(
        self: &Arc<Self>,
        root: PathBuf,
        args: serde_json::Map<String, serde_json::Value>,
        source: Option<SourceFence>,
        client: airk_core::usage::ClientFamily,
        original_ticket: RequestTicket,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> Result<Snapshot> {
        let project = original_ticket.project;
        let expires = original_ticket.expires;
        let request_args = serde_json::Value::Object(args.clone());
        let before = (
            original_ticket.scope,
            original_ticket.scalar_epoch,
            original_ticket.receipt,
        );
        let mut ticket = original_ticket;
        let scope = match source {
            Some(fence) => Some(CacheScope::Source(fence)),
            None => self.pinned_scope(root.clone(), project, &context).await?,
        };
        let Some(scope) = scope else {
            return Err(anyhow::anyhow!("registered status scope unavailable"));
        };
        if source.is_none() && !self.install_pinned_scope(before, scope) {
            return Ok(Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch: self.epoch.load(Ordering::Acquire),
                result: source_scope_superseded(),
                cached: None,
                submitted: false,
                reused: false,
                receipt: Default::default(),
            });
        }
        if *self.scope.lock().unwrap_or_else(|e| e.into_inner()) != Some(scope) {
            return Ok(Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch: self.epoch.load(Ordering::Acquire),
                result: source_scope_superseded(),
                cached: None,
                submitted: false,
                reused: false,
                receipt: self.receipt(),
            });
        }
        if source.is_none() && ticket.scope != Some(scope) {
            ticket = self.request_ticket(project, expires);
            ticket.receipt = Default::default(); // freshly authenticated metadata, no unrelated acknowledgment
        }
        if ticket.scope != Some(scope) {
            return Err(RetiredRequest.into());
        }
        let mut epoch = ticket.scalar_epoch;
        ensure!(!self.closed.load(Ordering::Acquire), "status owner closed");
        if expires.is_some_and(|until| Instant::now() >= until) {
            return Ok(Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch,
                result: source_scope_superseded(),
                cached: None,
                submitted: false,
                reused: false,
                receipt: self.receipt(),
            });
        }
        if let Some(cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .filter(|cached| {
                cached.scope == scope
                    && cached.options == request_args
                    && cached.epoch == epoch
                    && cached.cached.as_ref().is_some_and(|value| {
                        value.scope == scope
                            && Instant::now().saturating_duration_since(value.captured)
                                < Duration::from_secs(5)
                    })
            })
        {
            return Ok(Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch,
                result: cached.result.clone(),
                cached: cached.cached.as_ref().map(|value| CachedStatus {
                    scope: value.scope,
                    captured: value.captured,
                    observed_unix_ms: value.observed_unix_ms,
                    body: value.body.clone(),
                }),
                submitted: false,
                reused: true,
                receipt: cached.receipt,
            });
        }
        let mut channel = self.connection.lock().await;
        if expires.is_some_and(|until| Instant::now() >= until)
            || *self.scope.lock().unwrap_or_else(|e| e.into_inner()) != Some(scope)
        {
            return Ok(Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch,
                result: source_scope_superseded(),
                cached: None,
                submitted: false,
                reused: false,
                receipt: self.receipt(),
            });
        }
        let retained = channel.take().filter(|(bound, connection)| {
            self.transport_reusable(&ticket, Some(*bound), connection)
        });
        let mut connection = match retained {
            Some((_, connection)) => connection,
            None => {
                match Connection::connect_once_checked(
                    &root,
                    project,
                    client,
                    Some((self, &ticket)),
                )
                .await
                {
                    Ok(connection) => connection,
                    Err(error) => {
                        if error.is::<RetiredRequest>() || !self.ticket_current(&ticket) {
                            return Err(RetiredRequest.into());
                        }
                        self.accepting()?;
                        // No evidence query was submitted. A catalog refusal
                        // of read authority is reported as such, with the
                        // index's current work (U103); it is not a worker
                        // failure.
                        let work = if error.is::<airk_core::scoped_reads::ScopeReadRefused>() {
                            Some(
                                airk_supervisor::runtime_metadata::status_work(&root, project)
                                    .await,
                            )
                        } else {
                            None
                        };
                        let result = airk_mcp::unified::success(unsubmitted_status(work));
                        return Ok(Snapshot {
                            authority: ticket.authority,
                            options: request_args,
                            scope,
                            epoch,
                            result,
                            cached: None,
                            submitted: false,
                            reused: false,
                            receipt: self.receipt(),
                        });
                    }
                }
            }
        };
        if expires.is_some_and(|until| Instant::now() >= until) {
            return Ok(Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch,
                result: source_scope_superseded(),
                cached: None,
                submitted: false,
                reused: false,
                receipt: self.receipt(),
            });
        }
        self.accepting()?;
        ticket = self.authenticated_worker(ticket, connection.identity)?;
        // Evidence completion may invalidate scalar state while setup waits.
        // Begin this new observation at the current scalar epoch; scope and
        // authenticated worker authority remain independently fenced.
        epoch = self.epoch.load(Ordering::Acquire);
        if *self.scope.lock().unwrap_or_else(|e| e.into_inner()) != Some(scope) {
            if self.transport_reusable(&ticket, Some(scope), &connection) {
                *channel = Some((scope, connection));
            }
            return Ok(Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch,
                result: source_scope_superseded(),
                cached: None,
                submitted: false,
                reused: false,
                receipt: ticket.receipt,
            });
        }
        connection.restore_status_receipt(ticket.receipt);
        let _request = self.admit_ticket(&ticket)?;
        let result = connection
            .call_with_read_context("airk_status".into(), args, context)
            .await?;
        let receipt = connection.status_receipt();
        if self.transport_reusable(&ticket, Some(scope), &connection) {
            *channel = Some((scope, connection));
        }
        let snapshot = Snapshot {
            authority: ticket.authority,
            options: request_args.clone(),
            scope,
            epoch,
            cached: CachedStatus::new(scope, &result),
            result,
            submitted: true,
            reused: false,
            receipt,
        };
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !self.closed.load(Ordering::Acquire)
            && self.epoch.load(Ordering::Acquire) == epoch
            && expires.is_none_or(|until| Instant::now() < until)
            && snapshot.cached.as_ref().is_some_and(repeatable)
        {
            // Immutable logical observation only: no stream/read/transaction retained.
            let saved = Snapshot {
                authority: ticket.authority,
                options: request_args,
                scope,
                epoch,
                result: serde_json::Value::Null,
                cached: snapshot.cached.as_ref().map(|value| {
                    cached_status_without_live_counts(CachedStatus {
                        scope: value.scope,
                        captured: value.captured,
                        observed_unix_ms: value.observed_unix_ms,
                        body: value.body.clone(),
                    })
                }),
                submitted: snapshot.submitted,
                reused: false,
                receipt: snapshot.receipt,
            };
            *cache = Some(Arc::new(saved));
        }
        Ok(snapshot)
    }
    #[cfg(test)]
    pub(super) fn seed(&self, cached: CachedStatus) {
        let cached = cached_status_without_live_counts(cached);
        self.set_scope(cached.scope);
        let epoch = self.epoch.load(Ordering::Acquire);
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(Snapshot {
            authority: self
                .authority
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .generation,
            options: serde_json::json!({}),
            scope: cached.scope,
            epoch,
            result: serde_json::Value::Null,
            cached: Some(cached),
            submitted: false,
            reused: false,
            receipt: Default::default(),
        }));
    }
    pub(crate) async fn shutdown(&self) -> Result<()> {
        self.close();
        let mut state = self.state.lock().await;
        // Drain both owners even when the observer panics. A canceled drain keeps
        // the state and each actual handle in its slot for the next drain.
        let observed = if let State::Running(attempt) = &*state {
            attempt.join().await
        } else {
            Ok(())
        };
        let scoped = self.drain_scope().await;
        self.connection.lock().await.take();
        *state = State::Closed;
        match (observed, scoped) {
            (Err(error), Err(scope)) => {
                Err(error.context(format!("status scope drain also failed: {scope:#}")))
            }
            (Err(error), _) | (_, Err(error)) => Err(error),
            _ => Ok(()),
        }
    }
}
fn busy() -> serde_json::Value {
    let detail = serde_json::json!({"error":{"code":"direct_query_admission","reason":"busy","query_submitted":false,
        "retryable":true,"retry_after_ms":25,"fresh_brokerage_required":false}});
    serde_json::json!({"content":[{"type":"text","text":detail.to_string()}],"isError":true})
}
fn superseded() -> serde_json::Value {
    let detail = serde_json::json!({"error":{"code":"status_observation_superseded","query_submitted":true,
        "retryable":true,"fresh_brokerage_required":true}});
    serde_json::json!({"content":[{"type":"text","text":detail.to_string()}],"isError":true})
}

#[cfg(test)]
mod ownership_tests {
    use super::*;

    #[test]
    fn unbound_waiters_join_only_the_first_matching_authority() -> Result<()> {
        use airk_core::{identity::Incarnation, service::WorkerIdentity};
        let owner = StatusOwner::default();
        let scope = SourceFence {
            namespace: Incarnation::from_bytes([131; 16]),
            revision: 1,
            project: "ab".repeat(32).parse()?,
            fencing_generation: 1,
        };
        owner.source_scope(scope);
        let cold = owner.request_ticket(scope.project, None);
        let first = WorkerIdentity {
            service: Incarnation::from_bytes([132; 16]),
            worker: Incarnation::from_bytes([133; 16]),
            project: scope.project,
            fencing_generation: 1,
        };
        owner.authenticated_worker(cold, first)?;
        let joined = owner.after_evidence_wait(cold)?;
        assert!(owner.ticket_current(&joined));
        assert!(!joined.initial_authority);
        let known = owner.request_ticket(scope.project, None);
        let replacement = WorkerIdentity {
            worker: Incarnation::from_bytes([134; 16]),
            fencing_generation: 2,
            ..first
        };
        owner.authenticated_worker(known, replacement)?;
        assert!(
            owner.after_evidence_wait(cold).is_err(),
            "two bindings cannot promote an unbound waiter"
        );
        assert!(
            owner.after_evidence_wait(known).is_err(),
            "known authority replacement must retire the queued request"
        );
        let expired = owner.request_ticket(scope.project, Some(Instant::now()));
        assert!(owner.after_evidence_wait(expired).is_err());
        let changed = owner.request_ticket(scope.project, None);
        owner.source_scope(SourceFence {
            revision: 2,
            ..scope
        });
        assert!(owner.after_evidence_wait(changed).is_err());
        let closed = owner.request_ticket(scope.project, None);
        owner.close();
        assert!(owner.after_evidence_wait(closed).is_err());
        Ok(())
    }

    /// A ticket passes the wait while no worker is known. Another call then
    /// authenticates the first worker before this one asks for its setup.
    #[test]
    fn a_cold_ticket_joins_only_the_first_worker_at_setup_admission() -> Result<()> {
        use airk_core::{identity::Incarnation, service::WorkerIdentity};
        let source = SourceFence {
            namespace: Incarnation::from_bytes([135; 16]),
            revision: 1,
            project: "ab".repeat(32).parse()?,
            fencing_generation: 1,
        };
        let first = WorkerIdentity {
            service: Incarnation::from_bytes([136; 16]),
            worker: Incarnation::from_bytes([137; 16]),
            project: source.project,
            fencing_generation: 1,
        };
        let second = WorkerIdentity {
            worker: Incarnation::from_bytes([138; 16]),
            fencing_generation: 2,
            ..first
        };
        let passed_then_bound = || -> Result<(StatusOwner, RequestTicket)> {
            let owner = StatusOwner::default();
            owner.source_scope(source);
            let waited = owner.after_evidence_wait(owner.request_ticket(source.project, None))?;
            assert!(waited.initial_authority, "no worker is known at the wait");
            owner.authenticated_worker(owner.request_ticket(source.project, None), first)?;
            Ok((owner, waited))
        };
        let retired = |owner: &StatusOwner, ticket: &RequestTicket| {
            owner
                .admit_setup(ticket)
                .is_err_and(|error| error.is::<RetiredRequest>())
        };

        let (owner, waited) = passed_then_bound()?;
        // Health and Connect are two decisions with the same original ticket.
        owner.admit_setup(&waited)?;
        owner.admit_setup(&waited)?;
        assert!(!owner.ticket_current(&waited));
        assert!(
            owner.admit_ticket(&waited).is_err(),
            "a query needs the authenticated ticket"
        );
        let authenticated = owner.authenticated_worker(waited, first)?;
        owner.admit_ticket(&authenticated)?;
        let known = owner.request_ticket(source.project, None);
        owner.admit_setup(&known)?;
        let expired = RequestTicket {
            expires: Some(Instant::now()),
            ..waited
        };
        assert!(retired(&owner, &expired), "expired after the wait");
        owner.authenticated_worker(known, second)?;
        assert!(retired(&owner, &waited), "a second worker is not the first");
        assert!(retired(&owner, &known), "a known worker was replaced");
        assert!(
            retired(&owner, &authenticated),
            "a joined worker was replaced"
        );
        assert!(owner.admit_ticket(&authenticated).is_err());

        type NamedChange = (&'static str, fn(&StatusOwner, SourceFence));
        let changes: [NamedChange; 3] = [
            ("closed", |owner, _| owner.close()),
            ("new revision", |owner, source| {
                owner.source_scope(SourceFence {
                    revision: 2,
                    ..source
                })
            }),
            ("new namespace", |owner, source| {
                owner.source_scope(SourceFence {
                    namespace: Incarnation::from_bytes([139; 16]),
                    ..source
                })
            }),
        ];
        for (name, change) in changes {
            let (owner, waited) = passed_then_bound()?;
            owner.admit_setup(&waited)?;
            change(&owner, source);
            assert!(retired(&owner, &waited), "{name}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn source_and_pinned_cached_status_report_actual_reuse_and_original_age() -> Result<()> {
        use airk_core::service::ProjectRegistration;
        use airk_store::service::registry::ServiceRegistry;
        let temporary = airk_host::test_support::tempdir()?;
        let namespace = airk_core::identity::Incarnation::from_bytes([95; 16]);
        let mut registry = ServiceRegistry::open(temporary.path(), namespace)?;
        let project = ProjectRegistration::new(
            "/cache-source".into(),
            "/cache-data".into(),
            "fixture".into(),
        )?;
        registry.register(&project)?;
        let pinned = status_scope(temporary.path(), project.binding, None, None)?
            .context("pinned scope missing")?;
        let fence = match pinned {
            CacheScope::Registered(fence) => fence,
            _ => anyhow::bail!("registered pinned scope required"),
        };
        for source in [false, true] {
            let owner = Arc::new(StatusOwner::default());
            let scope = if source {
                CacheScope::Source(fence)
            } else {
                pinned
            };
            let result = airk_mcp::unified::success(serde_json::json!({
                "index_state": "available",
                "publication": {"token": "cached-original"},
                "vector_counts": {"vector_selected_files": 7, "vector_completed_files": 3}
            }));
            let mut cached =
                CachedStatus::new(scope, &result).context("cache construction failed")?;
            cached.captured = Instant::now() - Duration::from_secs(1);
            cached.observed_unix_ms = 123;
            let captured = cached.captured;
            owner.seed(cached);
            // No native control listener exists. Only actual cached reuse can
            // produce this available reply; pinned still observes real registry.
            let reply = owner
                .status(
                    temporary.path().into(),
                    project.binding,
                    Default::default(),
                    source.then_some(fence),
                    None,
                    airk_core::usage::ClientFamily::Unknown,
                )
                .await?;
            let body: serde_json::Value = serde_json::from_str(
                reply["content"][0]["text"]
                    .as_str()
                    .context("cache reply missing")?,
            )?;
            assert_eq!(body["cached"], true);
            assert_eq!(body["observed_unix_ms"], 123);
            assert!(body["cache_age_ms"].as_u64().context("cache age missing")? >= 1000);
            assert_eq!(body["publication"]["token"], "cached-original");
            assert_eq!(body["index_state"], "available");
            assert_eq!(reply["structuredContent"], body);
            assert!(
                body.get("vector_counts").is_none(),
                "reused status retained live-only vector progress"
            );
            assert_eq!(
                owner
                    .cache
                    .lock()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .cached
                    .as_ref()
                    .unwrap()
                    .captured,
                captured,
                "reuse must not rejuvenate its original capture time"
            );
            owner.shutdown().await?;
        }
        Ok(())
    }
    #[tokio::test]
    async fn fresh_ipc_status_keeps_live_counts_and_never_repeats_a_finished_current() -> Result<()>
    {
        let directory = airk_host::test_support::tempdir()?;
        let root = directory.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        let endpoint = local_ipc::endpoint(&root, "live-status-test")?;
        let mut listener = local_ipc::Listener::bind(&endpoint)?;
        let peer = tokio::spawn(async move {
            let mut stream = listener.accept().await?;
            // The second reply leaves the state out, as a reply does whose
            // state the client already knows.
            for freshness in [
                serde_json::json!({"describes":"folder","state":"current","checked_unix_ms":5}),
                serde_json::Value::Null,
                serde_json::json!({"describes":"folder","state":"unknown","reason":"watch_gap",
                    "checked_unix_ms":9}),
            ] {
                let query: Query = local_ipc::read_message(&mut stream, Duration::from_secs(5))
                    .await?
                    .context("missing fresh status query")?;
                ensure!(query.tool == "airk_status", "unexpected query");
                let mut body = serde_json::json!({
                    "index_state": "available",
                    "publication": {"token": "original-query"},
                    "vector_counts": {"vector_selected_files": 7, "vector_completed_files": 3}
                });
                if !freshness.is_null() {
                    body["freshness"] = freshness;
                }
                let reply = protocol::QueryResult {
                    result: airk_mcp::unified::success(body),
                    status_receipt: Default::default(),
                    rebind: false,
                    read_admission: None,
                };
                local_ipc::write_message(&mut stream, &reply, Duration::from_secs(5)).await?;
            }
            Ok::<_, anyhow::Error>(())
        });

        let project = "ab".repeat(32).parse()?;
        let fence = SourceFence {
            namespace: airk_core::identity::Incarnation::from_bytes([94; 16]),
            revision: 1,
            project,
            fencing_generation: 1,
        };
        let owner = Arc::new(StatusOwner::default());
        owner.source_scope(fence);
        let now = Instant::now();
        *owner.connection.lock().await = Some((
            CacheScope::Source(fence),
            Connection {
                member_channel: airk_host::read_attempt::member::RedeemedChannel::from_token(
                    airk_core::identity::Sha256Digest::from_bytes([18; 32]),
                ),
                read_scope: None,
                read_attempt_supported: false,
                stream: Some(local_ipc::connect(&endpoint).await?),
                identity: airk_core::service::WorkerIdentity {
                    service: airk_core::identity::Incarnation::from_bytes([1; 16]),
                    worker: airk_core::identity::Incarnation::from_bytes([2; 16]),
                    project,
                    fencing_generation: 1,
                },
                authorized_until: now + Duration::from_secs(55),
                last_finished: now,
                healthy: true,
                status_receipt: Default::default(),
            },
        ));
        let status = || {
            owner.status(
                root.clone(),
                project,
                Default::default(),
                Some(fence),
                None,
                airk_core::usage::ClientFamily::Unknown,
            )
        };
        // Neither of these may answer the request after it.
        for state in [serde_json::json!("current"), serde_json::Value::Null] {
            let fresh = status().await?;
            assert_eq!(fresh["structuredContent"]["cached"], false);
            assert_eq!(fresh["structuredContent"]["freshness"]["state"], state);
        }
        let fresh = status().await?;
        peer.await??;
        let body = &fresh["structuredContent"];
        assert_eq!(body["freshness"]["reason"], "watch_gap");
        assert_eq!(body["index_state"], "available");
        assert_eq!(body["cached"], false);
        assert_eq!(
            body["vector_counts"],
            serde_json::json!({"vector_selected_files": 7, "vector_completed_files": 3})
        );
        let reused = status().await?;
        let reused = &reused["structuredContent"];
        assert_eq!(reused["cached"], true);
        assert_eq!(reused["freshness"], body["freshness"]);
        assert_eq!(reused["publication"]["token"], "original-query");
        assert_eq!(reused["observed_unix_ms"], body["observed_unix_ms"]);
        assert!(reused.get("vector_counts").is_none());
        owner.shutdown().await?;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn coalesced_ipc_status_survives_all_waiters_then_eof_drain() -> Result<()> {
        let directory = airk_host::test_support::tempdir()?;
        let root = directory.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        let endpoint = local_ipc::endpoint(&root, "owned-status-test")?;
        let mut listener = local_ipc::Listener::bind(&endpoint)?;
        let (sent, submitted) = tokio::sync::oneshot::channel();
        let (release, finish) = tokio::sync::oneshot::channel();
        let receipt: airk_mcp::response::StatusReceipt = serde_json::from_value(
            serde_json::json!({"schema":"airk.status.receipt/2","freshness":"cd".repeat(32)}),
        )?;
        let peer = tokio::spawn(async move {
            let mut stream = listener.accept().await?;
            let query: Query = local_ipc::read_message(&mut stream, Duration::from_secs(5))
                .await?
                .context("missing status query")?;
            ensure!(query.tool == "airk_status", "unexpected query");
            let _ = sent.send(());
            finish.await?;
            local_ipc::write_message(&mut stream,&protocol::QueryResult{
                result:airk_mcp::unified::success(serde_json::json!({"index_state":"available","publication":{"token":"same"},
                    "freshness":{"describes":"folder","state":"unknown","reason":"watch_gap","checked_unix_ms":1}})),
                status_receipt:receipt,rebind:false,read_admission:None},Duration::from_secs(5)).await?;
            Ok::<_, anyhow::Error>(())
        });
        let project = "ab".repeat(32).parse()?;
        let stream = local_ipc::connect(&endpoint).await?;
        let now = Instant::now();
        let mut connection = Connection {
            member_channel: airk_host::read_attempt::member::RedeemedChannel::from_token(
                airk_core::identity::Sha256Digest::from_bytes([18; 32]),
            ),
            read_scope: None,
            read_attempt_supported: false,
            stream: Some(stream),
            identity: airk_core::service::WorkerIdentity {
                service: airk_core::identity::Incarnation::from_bytes([1; 16]),
                worker: airk_core::identity::Incarnation::from_bytes([2; 16]),
                project,
                fencing_generation: 1,
            },
            authorized_until: now + Duration::from_secs(55),
            last_finished: now,
            healthy: true,
            status_receipt: Default::default(),
        };
        let owner = Arc::new(StatusOwner::default());
        let fence = SourceFence {
            namespace: airk_core::identity::Incarnation::from_bytes([94; 16]),
            revision: 1,
            project,
            fencing_generation: 1,
        };
        owner.source_scope(fence);
        let scope = CacheScope::Source(fence);
        let authority = owner.authority.lock().unwrap().generation;
        let epoch = owner.epoch.load(Ordering::Acquire);
        let key = Key {
            project,
            source: Some(fence),
            expires: None,
            args: serde_json::json!({}),
        };
        {
            let first = owner.observe(key.clone(), None, move |owned| async move {
                let _accepted = owned.admit_request()?;
                let result = connection
                    .call("airk_status".into(), Default::default())
                    .await?;
                Ok(Snapshot {
                    authority,
                    options: serde_json::json!({}),
                    scope,
                    epoch,
                    result,
                    cached: None,
                    submitted: true,
                    reused: false,
                    receipt: connection.status_receipt(),
                })
            });
            tokio::pin!(first);
            tokio::select! {result=&mut first=>anyhow::bail!("completed before release: {result:?}"),result=submitted=>{result?;}}
            let mut other = Vec::new();
            for _ in 0..3 {
                let mut request = Box::pin(owner.observe(key.clone(), None, |_| async {
                    panic!("coalesced producer invoked")
                }));
                assert!(
                    std::future::poll_fn(|cx| std::task::Poll::Ready(request.as_mut().poll(cx)))
                        .await
                        .is_pending()
                );
                other.push(request);
            }
            drop(other);
            // Drop the final waiter before EOF: the actual submitted exchange stays owned.
        } // drops the actual first future, not merely its pinned reference
        owner.close();
        {
            let drain = owner.shutdown();
            tokio::pin!(drain);
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(drain.as_mut().poll(cx)))
                    .await
                    .is_pending()
            );
        }
        assert!(matches!(*owner.state.lock().await, State::Running(_)));
        release
            .send(())
            .map_err(|_| anyhow::anyhow!("peer disappeared"))?;
        owner.shutdown().await?;
        peer.await??;
        assert_eq!(owner.receipt(), Default::default());
        assert!(matches!(*owner.state.lock().await, State::Closed));
        Ok(())
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn canceled_shutdown_retains_actual_registry_worker_for_second_drain() -> Result<()> {
        let owner = Arc::new(StatusOwner::default());
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        *owner.scope_worker.lock().await = Some(tokio::task::spawn_blocking(move || {
            let _ = entered.send(());
            wait.recv().context("release registry fixture")?;
            Ok(None)
        }));
        started.await?;
        {
            let shutdown = owner.shutdown();
            tokio::pin!(shutdown);
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(shutdown.as_mut().poll(cx)))
                    .await
                    .is_pending()
            );
        }
        assert!(owner.closed.load(Ordering::Acquire));
        assert!(owner.scope_worker.lock().await.is_some());
        assert!(owner.admit_request().is_err());
        release.send(())?;
        owner.shutdown().await?;
        assert!(owner.scope_worker.lock().await.is_none());
        assert!(matches!(*owner.state.lock().await, State::Closed));
        Ok(())
    }
    #[tokio::test]
    async fn shared_status_typed_admission_retains_retry_without_replaying_observer() -> Result<()>
    {
        let project = "ab".repeat(32).parse()?;
        let owner = Arc::new(StatusOwner::default());
        let key = Key {
            project,
            source: None,
            expires: None,
            args: serde_json::json!({}),
        };
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, wait) = tokio::sync::oneshot::channel();
        let first = owner.observe(key.clone(), None, |_| async move {
            let _ = entered.send(());
            let _ = wait.await;
            Err(anyhow::Error::new(airk_store::quota::QuotaContention)
                .context("private ledger admission"))
        });
        tokio::pin!(first);
        tokio::select! {result=&mut first=>anyhow::bail!("premature result: {result:?}"),result=started=>{result?;}}
        let second = owner.observe(key, None, |_| async {
            panic!("duplicate typed-status producer")
        });
        tokio::pin!(second);
        assert!(
            std::future::poll_fn(|cx| std::task::Poll::Ready(second.as_mut().poll(cx)))
                .await
                .is_pending()
        );
        release
            .send(())
            .map_err(|_| anyhow::anyhow!("driver disappeared"))?;
        let (first, second) = tokio::join!(first, second);
        assert_eq!(first.as_ref().unwrap(), second.as_ref().unwrap());
        let reply = first?;
        let body: serde_json::Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(body["code"], "selection_busy");
        assert_eq!(body["retryable"], true);
        assert_eq!(body["action"], "repeat_same_request");
        assert!(!body.to_string().contains("private ledger"));
        owner.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn panic_fans_out_then_next_owned_observation_can_succeed() -> Result<()> {
        let project = "ab".repeat(32).parse()?;
        let owner = Arc::new(StatusOwner::default());
        let fence = SourceFence {
            namespace: airk_core::identity::Incarnation::from_bytes([95; 16]),
            revision: 1,
            project,
            fencing_generation: 1,
        };
        owner.source_scope(fence);
        let key = Key {
            project,
            source: Some(fence),
            expires: None,
            args: serde_json::json!({}),
        };
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, wait) = tokio::sync::oneshot::channel();
        {
            let first = owner.observe(key.clone(), None, |_| async move {
                let _ = entered.send(());
                let _ = wait.await;
                panic!("cohort-status-panic")
            });
            tokio::pin!(first);
            tokio::select! {result=&mut first=>anyhow::bail!("premature result: {result:?}"),result=started=>{result?;}}
            let second = owner.observe(key.clone(), None, |_| async {
                panic!("duplicate producer")
            });
            tokio::pin!(second);
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(second.as_mut().poll(cx)))
                    .await
                    .is_pending()
            );
            release
                .send(())
                .map_err(|_| anyhow::anyhow!("driver disappeared"))?;
            let (first, second) = tokio::join!(first, second);
            for error in [first.unwrap_err(), second.unwrap_err()] {
                assert!(format!("{error:#}").contains("cohort-status-panic"));
            }
        }
        assert!(matches!(*owner.state.lock().await, State::Idle));
        let authority = owner.authority.lock().unwrap().generation;
        let epoch = owner.epoch.load(Ordering::Acquire);
        let result = owner
            .observe(key, None, move |_| async move {
                Ok(Snapshot {
                    authority,
                    options: serde_json::json!({}),
                    scope: CacheScope::Source(fence),
                    epoch,
                    result: serde_json::json!({"recovered":true}),
                    cached: None,
                    submitted: true,
                    reused: false,
                    receipt: Default::default(),
                })
            })
            .await?;
        assert_eq!(result["recovered"], true);
        owner.shutdown().await?;
        Ok(())
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn canceled_failure_drain_retains_original_driver_panic() -> Result<()> {
        let owner = StatusOwner::default();
        let (sender, result) = tokio::sync::watch::channel(None);
        drop(sender);
        let attempt = Attempt {
            key: Key {
                project: "ab".repeat(32).parse()?,
                source: None,
                expires: None,
                args: serde_json::json!({}),
            },
            result,
            task: tokio::sync::Mutex::new(Some(tokio::spawn(async {
                panic!("original-status-driver-panic")
            }))),
            joined: Default::default(),
            failure: Default::default(),
        };
        let original = attempt.join().await.unwrap_err();
        assert!(format!("{original:#}").contains("original-status-driver-panic"));
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        *owner.scope_worker.lock().await = Some(tokio::task::spawn_blocking(move || {
            let _ = entered.send(());
            wait.recv()?;
            Ok(None)
        }));
        started.await?;
        {
            let failed = attempt.failed(&owner);
            tokio::pin!(failed);
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(failed.as_mut().poll(cx)))
                    .await
                    .is_pending()
            );
        }
        assert!(owner.scope_worker.lock().await.is_some());
        release.send(())?;
        let error = match attempt.failed(&owner).await {
            Err(error) => error,
            Ok(_) => panic!("panic became success"),
        };
        assert!(format!("{error:#}").contains("original-status-driver-panic"));
        assert!(!format!("{error:#}").contains("ended without result"));
        assert!(owner.scope_worker.lock().await.is_none());
        Ok(())
    }
    #[test]
    fn exact_request_admission_linearizes_before_close_without_reusable_authority() {
        let owner = StatusOwner::default();
        let _accepted = owner.admit_request().unwrap();
        owner.close();
        assert!(owner.admit_request().is_err());
    }
    #[test]
    fn late_old_scope_receipt_cannot_acknowledge_replacement() -> Result<()> {
        let owner = StatusOwner::default();
        let old = SourceFence {
            namespace: airk_core::identity::Incarnation::from_bytes([92; 16]),
            revision: 7,
            project: "ab".repeat(32).parse()?,
            fencing_generation: 1,
        };
        owner.source_scope(old);
        let captured = owner.receipt_fence();
        let receipt: airk_mcp::response::StatusReceipt = serde_json::from_value(
            serde_json::json!({"schema":"airk.status.receipt/2","freshness":"cd".repeat(32)}),
        )?;
        owner.source_scope(SourceFence { revision: 8, ..old });
        owner.adopt_receipt(captured, receipt);
        assert_eq!(owner.receipt(), Default::default());
        let current = owner.receipt_fence();
        owner.adopt_receipt(current, receipt);
        assert_eq!(owner.receipt(), receipt);
        Ok(())
    }
    #[test]
    fn same_head_invalidation_returns_snapshot_note_without_receipt_ack() -> Result<()> {
        let owner = StatusOwner::default();
        let fence = SourceFence {
            namespace: airk_core::identity::Incarnation::from_bytes([93; 16]),
            revision: 7,
            project: "ab".repeat(32).parse()?,
            fencing_generation: 1,
        };
        owner.source_scope(fence);
        let result = airk_mcp::unified::success(serde_json::json!({
            "index_state": "available", "publication": {"token": "original-query"},
            "vector_counts": {
                "vector_selected_files": 7,
                "vector_completed_files": 3
            }
        }));
        let mut cached = CachedStatus::new(CacheScope::Source(fence), &result).unwrap();
        cached.observed_unix_ms = 123;
        let receipt = serde_json::from_value(
            serde_json::json!({"schema":"airk.status.receipt/2","freshness":"cd".repeat(32)}),
        )?;
        let authority = owner.authority.lock().unwrap().generation;
        let snapshot = Snapshot {
            authority,
            options: serde_json::json!({}),
            scope: CacheScope::Source(fence),
            epoch: owner.epoch.load(Ordering::Acquire),
            result,
            cached: Some(cached),
            submitted: true,
            reused: false,
            receipt,
        };
        owner.invalidate(); // model/work/pause may change while publication stays identical
        let reply = owner.reply(&snapshot, None, false)?;
        let detail: serde_json::Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(reply["isError"], false);
        assert_eq!(reply["structuredContent"], detail);
        assert_eq!(detail["status_observation"]["superseded"], true);
        assert_eq!(
            detail["status_observation"]["reason"],
            "scalar_invalidation"
        );
        assert_eq!(detail["publication"]["token"], "original-query");
        assert!(
            detail.get("vector_counts").is_none(),
            "superseded status retained live-only vector progress"
        );
        assert_eq!(detail["observed_unix_ms"], 123);
        assert_eq!(detail["cached"], false);
        assert_eq!(owner.receipt(), Default::default());
        assert!(owner.cache_empty());
        // An invalidated cached hit cannot masquerade as a fresh observation.
        assert_eq!(owner.reply(&snapshot, None, true)?["isError"], true);
        // Worker replacement and expired source grants remain hard failures.
        owner.authority.lock().unwrap().generation += 1;
        assert_eq!(owner.reply(&snapshot, None, false)?["isError"], true);
        owner.authority.lock().unwrap().generation = snapshot.authority;
        assert_eq!(
            owner.reply(&snapshot, Some(Instant::now()), false)?["isError"],
            true
        );
        owner.source_scope(SourceFence {
            revision: 8,
            ..fence
        });
        assert_eq!(owner.reply(&snapshot, None, false)?["isError"], true);
        owner.close();
        assert!(owner.reply(&snapshot, None, false).is_err());
        Ok(())
    }
}

/// The status body when no index query was submitted (`work` present: the
/// catalog refused read authority, U103; absent: no worker was reached).
fn unsubmitted_status(work: Option<serde_json::Value>) -> serde_json::Value {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| {
            u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
        });
    use airk_core::index_freshness::{FolderFreshness, FreshnessCoverage};
    // This route has no catalog session, and so no index ID to name.
    let freshness = FolderFreshness::unavailable(
        None,
        if work.is_some() {
            FreshnessCoverage::Selection
        } else {
            FreshnessCoverage::Folder
        },
        now,
    );
    match work {
        Some(work) => {
            serde_json::json!({"schema":airk_kernel::INDEX_STATUS_SCHEMA,"version":env!("CARGO_PKG_VERSION"),"health":"unknown",
            "index_state":"unknown","publication":null,"files":null,"chunks":null,"freshness":freshness,
            "index_error":{"code":"index_read_unavailable","message":"The current selection cannot read this index. In AIRK Management, open Projects and choose a project that includes it, or open Indexes and sources and select Make this folder searchable."},
            "work":work})
        }
        None => {
            serde_json::json!({"schema":airk_kernel::INDEX_STATUS_SCHEMA,"version":env!("CARGO_PKG_VERSION"),"health":"unknown",
            "index_state":"unavailable","publication":null,"files":null,"chunks":null,"freshness":freshness,
            "index_error":{"code":"index_worker_unavailable","message":"No index query was submitted. Call diagnostics for service and queued-job diagnosis."}})
        }
    }
}

#[cfg(test)]
mod unsubmitted_status_tests {
    #[test]
    fn a_read_authority_refusal_is_reported_with_its_cause_and_work() {
        let work = serde_json::json!({"progress":{"phase":"publishing","committed_changes":992}});
        let body = super::unsubmitted_status(Some(work.clone()));
        assert_eq!(body["index_state"], "unknown");
        assert_eq!(body["index_error"]["code"], "index_read_unavailable");
        assert_eq!(body["work"], work);
        assert_eq!(body["freshness"]["state"], "unknown");
        assert_eq!(body["freshness"]["reason"], "evidence_unavailable");
        assert_eq!(body["freshness"]["describes"], "selection");
        let body = super::unsubmitted_status(None);
        assert_eq!(body["freshness"]["describes"], "folder");
        assert_eq!(body["index_state"], "unavailable");
        assert_eq!(body["schema"], "airk.index.status/3");
        assert_eq!(body["index_error"]["code"], "index_worker_unavailable");
        assert!(body.get("work").is_none());
    }
}

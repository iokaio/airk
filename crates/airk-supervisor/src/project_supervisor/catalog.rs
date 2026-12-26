// SPDX-License-Identifier: Apache-2.0
//! Native catalog ports inside the existing Supervisor actor; no second owner.
#![allow(dead_code)]
use super::*;
use crate::{
    catalog_admission::{FenceTicket, InstallTicket, IssueTicket, NativeCatalogAdmission},
    catalog_authority::{OpenConnectRequest, SelectionConnectRequest},
    catalog_coordinator::CatalogControl,
};
use airk_core::catalog_management::CatalogOperation;
use airk_core::service::{ConnectionGrant, MAX_GRANT_TTL_MS, PROTOCOL_VERSION, ScopedReadRef};
use airk_store::service::registry::{
    SavedScopeExpired,
    catalog::{look::Look, operations::FenceTarget},
};
use std::{
    sync::Weak,
    time::{SystemTime, UNIX_EPOCH},
};

/// A drained in-process owner has not been observed to exit yet; the caller
/// asks again. Never a reap receipt and never a release of its resources.
#[derive(Debug)]
struct WorkerDrainPending;
impl std::fmt::Display for WorkerDrainPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("native worker drain pending: the owner is stopping")
    }
}
impl std::error::Error for WorkerDrainPending {}
/// The owner's stop grace and drain period, plus actor-turn margin.
const WORKER_DRAIN_BUDGET: Duration = OWNER_STOP_GRACE
    .saturating_add(IN_PROCESS_DRAIN)
    .saturating_add(Duration::from_secs(5));

pub(super) enum Operation {
    Attach,
    AdministrativeRead {
        project: ProjectBinding,
        demand: ResidentDemand,
    },
    ResolveSourceChange {
        project: ProjectBinding,
        begin_operation: Incarnation,
    },
    /// The look was made before this call. The supervisor owns every worker, so
    /// it never waits for the drive of a folder.
    Connect {
        selection: ConnectionSelection,
        look: Look,
        lifetime: Duration,
        demand: ResidentDemand,
    },
    Revoke {
        ticket: FenceTicket,
        target: FenceTarget,
    },
    /// Owner or local-fence revocation of a selection scope (§3.3): no
    /// `FenceTicket`, nothing persisted.
    RevokeSelection {
        worker: WorkerIdentity,
        scope: ScopedReadRef,
    },
    Reaped {
        worker: WorkerIdentity,
    },
    CaptureWorkers {
        ticket: FenceTicket,
        backing: ProjectBinding,
    },
    DrainWorker {
        ticket: FenceTicket,
        worker: WorkerIdentity,
    },
    FinishWorkerDrains {
        receipt: Box<airk_core::catalog_fences::FencedReceipt>,
    },
}
pub(super) enum ConnectionSelection {
    /// An in-memory W4/A2 selection grant (§3.2 step 4): in process only.
    Selection(Box<SelectionConnectRequest>),
    /// U105: one whole index of an open agent read: in process only.
    Open(Box<OpenConnectRequest>),
}
/// The authority one connection installs.
enum BuiltAuthority {
    Selection(airk_kernel::scoped_reads::SelectionReadAuthority),
    Open(airk_kernel::scoped_reads::OpenReadAuthority),
}
impl BuiltAuthority {
    fn backing(&self) -> ProjectBinding {
        match self {
            Self::Selection(authority) => authority.backing,
            Self::Open(authority) => authority.backing,
        }
    }
}
pub(super) enum Response {
    Attached,
    AdministrativeRead(Box<NativeAdministrativeRead>),
    SourceChangeResolved(Box<airk_core::catalog_source_change::SourceChangeObservation>),
    Connection(Box<ScopedConnectionDelivery>),
    Revoked,
    Reaped(bool),
    Captured(Box<airk_catalog_control::catalog_admission::FencePlan>),
    Drained,
}
/// Internal one-use credential owner. There is no credential/response getter or
/// serde implementation: Runtime can only execute the canonical native read.
pub struct NativeAdministrativeRead {
    root: PathBuf,
    gate: NativeCatalogAdmission,
    issue: IssueTicket,
    role: String,
    grant: ConnectionGrant,
}
impl NativeAdministrativeRead {
    pub async fn connect(
        mut self,
        client: airk_core::usage::ClientFamily,
    ) -> Result<NativeAdministrativeConnection> {
        self.gate.check_issue(self.issue)?;
        self.gate
            .require_worker_start(self.grant.identity.project)?;
        let mut stream = tokio::time::timeout(
            Duration::from_secs(5),
            local_ipc::connect(&local_ipc::endpoint(&self.root, &self.role)?),
        )
        .await??;
        self.grant.client = client;
        local_ipc::write_message(&mut stream, &self.grant, Duration::from_secs(5)).await?;
        let accepted: protocol::Accepted =
            local_ipc::read_message(&mut stream, Duration::from_secs(5))
                .await?
                .context("native administrative grant refused")?;
        ensure!(
            accepted.identity == self.grant.identity,
            "native administrative worker changed"
        );
        self.gate.check_issue(self.issue)?;
        let clock = self
            .gate
            .catalog_clock()
            .context("native administrative clock unavailable")?;
        self.gate
            .with_administrative_worker(clock.namespace, self.grant.identity, || ())?;
        Ok(NativeAdministrativeConnection {
            gate: self.gate,
            key: AdministrativeKey {
                namespace: clock.namespace,
                worker: self.grant.identity,
                caller: self.grant.caller,
                client,
            },
            stream,
            authorized_until: Instant::now() + Duration::from_secs(55),
            last_finished: Instant::now(),
            healthy: true,
            status_receipt: Default::default(),
        })
    }
}
/// The purpose is enforced by this distinct native type, never a wire field.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AdministrativeKey {
    pub namespace: Incarnation,
    pub worker: WorkerIdentity,
    pub caller: Incarnation,
    pub client: airk_core::usage::ClientFamily,
}
pub struct NativeAdministrativeConnection {
    gate: NativeCatalogAdmission,
    key: AdministrativeKey,
    stream: local_ipc::Stream,
    authorized_until: Instant,
    last_finished: Instant,
    healthy: bool,
    status_receipt: airk_mcp::response::StatusReceipt,
}
impl NativeAdministrativeConnection {
    pub fn key(&self) -> AdministrativeKey {
        self.key
    }
    pub fn reusable(&self, key: AdministrativeKey) -> bool {
        self.key == key
            && self.healthy
            && Instant::now() < self.authorized_until
            && self.last_finished.elapsed() < Duration::from_secs(25)
            && self
                .gate
                .with_administrative_worker(key.namespace, key.worker, || ())
                .is_ok()
    }
    pub async fn read(
        &mut self,
        request: airk_core::native_reads::NativeRead,
    ) -> Result<serde_json::Value> {
        ensure!(
            self.reusable(self.key),
            "native_administrative_connection_rebind"
        );
        // A canceled reader must never put a stream with an unread reply back
        // into the cache. Worker admission remains owned until actual finish.
        self.healthy = false;
        let query = protocol::Query {
            read_attempt: None,
            frontend: None,
            tool: String::new(),
            arguments: Default::default(),
            native: Some(request),
            status_receipt: self.status_receipt,
        };
        self.write(&query).await?;
        let result: protocol::QueryResult =
            local_ipc::read_message(&mut self.stream, Duration::from_secs(120))
                .await?
                .context("native administrative read unavailable")?;
        self.status_receipt = result.status_receipt;
        self.last_finished = Instant::now();
        self.healthy = !result.rebind;
        Ok(result.result)
    }
    async fn write(&mut self, query: &protocol::Query) -> Result<()> {
        let mut frame = Vec::new();
        service_ipc::write_frame_limited(&mut frame, query, MAX_FRAME_BYTES)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), async {
            let mut offset = 0;
            while offset < frame.len() {
                let count = std::future::poll_fn(|cx| {
                    if Instant::now() >= deadline {
                        return std::task::Poll::Ready(Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "native administrative write deadline",
                        )));
                    }
                    self.gate
                        .with_administrative_worker(self.key.namespace, self.key.worker, || {
                            if Instant::now() >= deadline {
                                return std::task::Poll::Ready(Err(std::io::Error::new(
                                    std::io::ErrorKind::TimedOut,
                                    "native administrative write deadline",
                                )));
                            }
                            tokio::io::AsyncWrite::poll_write(
                                std::pin::Pin::new(&mut self.stream),
                                cx,
                                &frame[offset..],
                            )
                        })
                        .unwrap_or_else(|_| {
                            std::task::Poll::Ready(Err(std::io::Error::new(
                                std::io::ErrorKind::PermissionDenied,
                                "native_administrative_connection_rebind",
                            )))
                        })
                })
                .await?;
                ensure!(count > 0, "native administrative stream closed");
                offset += count;
            }
            std::future::poll_fn(|cx| {
                if Instant::now() >= deadline {
                    return std::task::Poll::Ready(Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "native administrative flush deadline",
                    )));
                }
                self.gate
                    .with_administrative_worker(self.key.namespace, self.key.worker, || {
                        if Instant::now() >= deadline {
                            return std::task::Poll::Ready(Err(std::io::Error::new(
                                std::io::ErrorKind::TimedOut,
                                "native administrative flush deadline",
                            )));
                        }
                        tokio::io::AsyncWrite::poll_flush(std::pin::Pin::new(&mut self.stream), cx)
                    })
                    .unwrap_or_else(|_| {
                        std::task::Poll::Ready(Err(std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            "native_administrative_connection_rebind",
                        )))
                    })
            })
            .await?;
            Ok::<(), anyhow::Error>(())
        })
        .await
        .context("native administrative write deadline")??;
        Ok(())
    }
}

/// Owns protected connection bytes until their actual delivery boundary. This
/// has no raw response accessor, Clone, Debug or Serialize implementation.
pub struct ScopedConnectionDelivery {
    gate: NativeCatalogAdmission,
    issue: IssueTicket,
    worker: WorkerIdentity,
    scope: ScopedReadRef,
    response: ControlResponse,
}
impl ScopedConnectionDelivery {
    /// Guard the metadata actor's nonblocking handoff too; the receiver still
    /// cannot expose bytes except through the guarded final writer below.
    pub fn handoff_native(self, reply: tokio::sync::oneshot::Sender<Result<Self>>) {
        let gate = self.gate.clone();
        let mut sender = Some(reply);
        let checked = gate.with_scope_issue(self.issue, self.worker, self.scope, || {
            // Discard an undelivered owner under this same guard. This type has
            // no custom Drop and cannot recursively acquire the gate. Accepted
            // installation/resource effects remain owned by the worker.
            let _ = sender.take().expect("single native handoff").send(Ok(self));
        });
        if let Err(error) = checked
            && let Some(sender) = sender
        {
            let _ = sender.send(Err(error));
        }
    }
    fn handoff(self, reply: &SyncSender<Result<Response>>) {
        let gate = self.gate.clone();
        let checked = gate.with_scope_issue(self.issue, self.worker, self.scope, || {
            // The real one-slot handoff is nonblocking and stays inside the
            // guard. A closed receiver never rolls back accepted native work.
            let _ = reply.try_send(Ok(Response::Connection(Box::new(self))));
        });
        if let Err(error) = checked {
            let _ = reply.try_send(Err(error));
        }
    }
    /// Hand a selection connection's grant to the service's own M3 handler
    /// (N2). The issue check and the live-nonce check guard the hand-over.
    /// Every connection is a selection
    /// or open connection since reviewed grants were removed (entry 68
    /// part 3), so none is written to a pipe.
    pub fn take_in_process(self) -> Result<ConnectionGrant> {
        let Self {
            gate,
            issue,
            worker,
            scope,
            response,
        } = self;
        gate.with_scope_issue(issue, worker, scope, move || match response {
            ControlResponse::Connection { grant, .. } if grant.scope == Some(scope) => Ok(grant),
            _ => Err(anyhow::anyhow!(
                "native selection connection payload differs"
            )),
        })?
    }
}

/// Used by the actual Supervisor reply site, rather than guarding construction
/// of a response that could cross the queue after admission had already closed.
pub(super) fn send_reply(reply: &SyncSender<Result<Response>>, result: Result<Response>) {
    match result {
        Ok(Response::Connection(delivery)) => (*delivery).handoff(reply),
        other => {
            let _ = reply.try_send(other);
        }
    }
}

/// Weak queue ownership lets Supervisor stop/drain even if a caller retains a port.
#[derive(Clone)]
pub struct CatalogControlHandle {
    sender: Weak<SyncSender<Envelope>>,
    gate: NativeCatalogAdmission,
    source: Option<crate::source_supervisor::SourceWake>,
}
#[derive(Debug)]
struct NativePredecessorsPending;
impl std::fmt::Display for NativePredecessorsPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("native_predecessors_pending")
    }
}
impl std::error::Error for NativePredecessorsPending {}
impl Supervisor {
    pub fn catalog_control(&self, gate: NativeCatalogAdmission) -> Result<CatalogControlHandle> {
        let handle = CatalogControlHandle {
            sender: Arc::downgrade(self.sender.as_ref().context("supervisor closed")?),
            gate,
            source: None,
        };
        handle.attach_before(Instant::now() + Duration::from_secs(30))?;
        Ok(handle)
    }
}
impl CatalogControlHandle {
    pub fn with_source_wake(mut self, source: crate::source_supervisor::SourceWake) -> Self {
        self.source = Some(source);
        self
    }
    /// Wake the supervisor immediately so a running worker observes updated
    /// `WorkControl` (for example cancellation) without waiting up to 1 s.
    pub fn wake_work_control(&self, project: ProjectBinding) {
        if let Some(sender) = self.sender.upgrade() {
            let _ = sender.try_send(Envelope::WakeWorkControl { project });
        }
    }
    pub fn resolve_source_change(
        &self,
        project: ProjectBinding,
        begin_operation: Incarnation,
    ) -> Result<airk_core::catalog_source_change::SourceChangeObservation> {
        match self.call(Operation::ResolveSourceChange {
            project,
            begin_operation,
        })? {
            Response::SourceChangeResolved(observation) => Ok(*observation),
            _ => anyhow::bail!("unexpected native source resolution response"),
        }
    }
    fn attach_before(&self, deadline: Instant) -> Result<()> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            ensure!(
                !remaining.is_zero(),
                "native catalog startup predecessor deadline exceeded"
            );
            match self.call_with_timeout(Operation::Attach, remaining.min(Duration::from_secs(15)))
            {
                Ok(Response::Attached) => return Ok(()),
                Err(error) if error.downcast_ref::<NativePredecessorsPending>().is_some() => {
                    let delay = deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(100));
                    if !delay.is_zero() {
                        std::thread::sleep(delay);
                    }
                }
                Ok(_) => anyhow::bail!("catalog port attachment failed"),
                Err(error) => return Err(error),
            }
        }
    }
    pub fn administrative_read(
        &self,
        project: ProjectBinding,
        demand: ResidentDemand,
    ) -> Result<NativeAdministrativeRead> {
        match self.call(Operation::AdministrativeRead { project, demand })? {
            Response::AdministrativeRead(read) => Ok(*read),
            _ => anyhow::bail!("unexpected native administrative response"),
        }
    }
    fn call(&self, operation: Operation) -> Result<Response> {
        self.call_with_timeout(operation, Duration::from_secs(15))
    }
    fn call_with_timeout(&self, operation: Operation, budget: Duration) -> Result<Response> {
        let (reply, receive) = mpsc::sync_channel(1);
        let sender = self.sender.upgrade().context("catalog supervisor closed")?;
        let connection_setup = matches!(
            &operation,
            Operation::Connect { .. } | Operation::AdministrativeRead { .. }
        );
        sender
            .try_send(Envelope::Catalog {
                gate: self.gate.clone(),
                operation: Box::new(operation),
                reply,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) if connection_setup => {
                    anyhow::Error::new(ConnectionSetupPending::Queue)
                }
                _ => anyhow::anyhow!("catalog supervisor unavailable"),
            })?;
        drop(sender);
        // Dropping this waiter never cancels accepted actor work or frees native
        // query/work capacity. A late exact ACK updates the shared fence ledger.
        receive.recv_timeout(budget).map_err(|error| {
            const UNKNOWN: &str = "catalog native outcome unknown";
            // No query has been sent, and a grant that comes later is dropped, so
            // a connection that took too long may be asked for again.
            if connection_setup && error == mpsc::RecvTimeoutError::Timeout {
                return anyhow::Error::new(SavedScopeExpired).context(UNKNOWN);
            }
            anyhow::Error::new(error).context(UNKNOWN)
        })?
    }
    /// In-process admission of one index of an in-memory selection grant
    /// (§3.2 step 4). The caller consumes the result only through
    /// `ScopedConnectionDelivery::take_in_process`.
    pub fn issue_selection(
        &self,
        request: SelectionConnectRequest,
        look: Look,
        lifetime: Duration,
    ) -> Result<super::ScopedConnectionDelivery> {
        ensure!(
            !lifetime.is_zero() && lifetime <= Duration::from_secs(300),
            "invalid native selection connection budget"
        );
        match self.call(Operation::Connect {
            selection: ConnectionSelection::Selection(Box::new(request)),
            look,
            lifetime,
            demand: ResidentDemand::one_shot(Instant::now()),
        })? {
            Response::Connection(delivery) => Ok(*delivery),
            _ => anyhow::bail!("unexpected native selection connection response"),
        }
    }
    /// U105: in-process admission of one whole index of an open agent read,
    /// under the agent nonce the service's agent plane registered. Consumed
    /// only through `ScopedConnectionDelivery::take_in_process`.
    pub fn issue_open(
        &self,
        request: OpenConnectRequest,
        look: Look,
        lifetime: Duration,
        demand: ResidentDemand,
    ) -> Result<super::ScopedConnectionDelivery> {
        ensure!(
            !lifetime.is_zero() && lifetime <= Duration::from_secs(300),
            "invalid native open connection budget"
        );
        match self.call(Operation::Connect {
            selection: ConnectionSelection::Open(Box::new(request)),
            look,
            lifetime,
            demand,
        })? {
            Response::Connection(delivery) => Ok(*delivery),
            _ => anyhow::bail!("unexpected native open connection response"),
        }
    }
    /// Send `RevokeScope` for each pair `NativeCatalogAdmission::
    /// revoke_selection` returned. Call with no lock held (§3.7). Every pair
    /// is attempted; the first failure is returned after the rest.
    pub fn revoke_selection_scopes(
        &self,
        pairs: Vec<(WorkerIdentity, ScopedReadRef)>,
    ) -> Result<()> {
        let mut first = None;
        for (worker, scope) in pairs {
            if let Err(error) = self.revoke_selection_scope(worker, scope) {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }
    fn call_while_owner_is_leaving(
        &self,
        operation: impl Fn() -> Operation,
        budget: Duration,
    ) -> Result<Response> {
        let deadline = Instant::now() + budget;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            ensure!(
                !remaining.is_zero(),
                "native worker drain incomplete by its deadline"
            );
            match self.call_with_timeout(operation(), remaining.min(Duration::from_secs(15))) {
                Err(error) if error.is::<WorkerDrainPending>() => {
                    std::thread::sleep(
                        deadline
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(25)),
                    );
                }
                result => return result,
            }
        }
    }

    fn revoke_selection_scope(&self, worker: WorkerIdentity, scope: ScopedReadRef) -> Result<()> {
        ensure!(
            matches!(
                self.call_while_owner_is_leaving(
                    || Operation::RevokeSelection { worker, scope },
                    Duration::from_secs(15)
                )?,
                Response::Revoked
            ),
            "unexpected native selection revocation response"
        );
        Ok(())
    }
}
impl CatalogControl for CatalogControlHandle {
    fn fence_source_policy(
        &self,
        project: ProjectBinding,
        operation_id: Incarnation,
    ) -> Result<()> {
        self.source
            .as_ref()
            .context("native source policy watcher port unavailable")?
            .fence_policy(project, operation_id)
    }
    fn release_source_policy(
        &self,
        project: ProjectBinding,
        operation_id: Incarnation,
    ) -> Result<()> {
        self.source
            .as_ref()
            .context("native source policy watcher port unavailable")?
            .release_policy(project, operation_id)
    }
    fn uses_gate(&self, gate: &NativeCatalogAdmission) -> bool {
        self.gate.same_instance(gate)
    }
    fn revoke(&self, ticket: &FenceTicket, target: &FenceTarget) -> Result<()> {
        ensure!(
            matches!(
                self.call_while_owner_is_leaving(
                    || Operation::Revoke {
                        ticket: ticket.clone(),
                        target: target.clone()
                    },
                    Duration::from_secs(15)
                )?,
                Response::Revoked
            ),
            "unexpected catalog revocation response"
        );
        Ok(())
    }
    fn revoke_selection(&self, worker: WorkerIdentity, scope: ScopedReadRef) -> Result<()> {
        self.revoke_selection_scope(worker, scope)
    }
    fn confirm_reaped(&self, worker: WorkerIdentity) -> Result<bool> {
        match self.call(Operation::Reaped { worker })? {
            Response::Reaped(value) => Ok(value),
            _ => anyhow::bail!("unexpected catalog reap response"),
        }
    }
    fn capture_workers(
        &self,
        ticket: &FenceTicket,
        backing: ProjectBinding,
    ) -> Result<airk_catalog_control::catalog_admission::FencePlan> {
        match self.call(Operation::CaptureWorkers {
            ticket: ticket.clone(),
            backing,
        })? {
            Response::Captured(plan) => Ok(*plan),
            _ => anyhow::bail!("unexpected native worker census response"),
        }
    }
    fn drain_worker(&self, ticket: &FenceTicket, worker: WorkerIdentity) -> Result<()> {
        // An in-process owner stops cooperatively and is reaped on a later
        // actor turn, so a pending drain is asked again until the owner's stop
        // grace and drain period have passed; after that it is quarantined.
        match self.call_while_owner_is_leaving(
            || Operation::DrainWorker {
                ticket: ticket.clone(),
                worker,
            },
            WORKER_DRAIN_BUDGET,
        )? {
            Response::Drained => Ok(()),
            _ => anyhow::bail!("unexpected native worker drain response"),
        }
    }
    fn finish_worker_drains(
        &self,
        receipt: &airk_core::catalog_fences::FencedReceipt,
    ) -> Result<()> {
        if receipt.proof.worker_obligation.is_none() {
            return Ok(());
        }
        ensure!(
            matches!(
                self.call(Operation::FinishWorkerDrains {
                    receipt: Box::new(receipt.clone())
                })?,
                Response::Drained
            ),
            "unexpected native worker drain response"
        );
        Ok(())
    }
}

pub(super) enum Expected {
    ResolveSourceChange {
        worker: WorkerIdentity,
        nonce: Incarnation,
        begin_operation: Incarnation,
    },
    Admin {
        worker: WorkerIdentity,
        caller: Incarnation,
        nonce: Incarnation,
    },
    Install(InstallTicket),
    Revoke {
        ticket: FenceTicket,
        target: FenceTarget,
    },
    /// A selection scope's revocation: no `FenceTicket` (N1).
    RevokeSelection {
        worker: WorkerIdentity,
        scope: ScopedReadRef,
    },
    Grant {
        worker: WorkerIdentity,
        scope: ScopedReadRef,
        caller: Incarnation,
    },
}
pub(super) struct Pending {
    gate: NativeCatalogAdmission,
    expected: Expected,
}
enum Exchange {
    SourceChangeResolved(Box<airk_core::catalog_source_change::SourceChangeObservation>),
    AdminGrant(ConnectionGrant),
    Installed,
    Revoked,
    Grant(ConnectionGrant),
}
impl Pending {
    fn accept(self, reply: Reply) -> Result<Result<Exchange>> {
        // Outer failure means an unidentifiable/corrupt reply or an installation
        // that cannot settle its retained lease: quarantine. Inner failure means
        // the exact non-install exchange settled but authority changed/refused.
        // A failed installation cannot settle the supervisor's retained lease:
        // the worker may have rejected the first install or retained an older
        // generation. Retire this worker through the existing native drain/reap
        // path instead of repeatedly renewing a scope it may never have owned.
        if matches!(reply, Reply::Failed) && matches!(&self.expected, Expected::Install(_)) {
            anyhow::bail!("native scope installation refused; worker retirement required");
        }
        if matches!(reply, Reply::Failed)
            && !matches!(
                &self.expected,
                Expected::Admin { .. } | Expected::ResolveSourceChange { .. }
            )
        {
            return Ok(Err(anyhow::anyhow!("native catalog command refused")));
        }
        match (self.expected, reply) {
            (
                Expected::ResolveSourceChange {
                    worker,
                    nonce,
                    begin_operation,
                },
                Reply::SourceChangeResolution {
                    identity,
                    nonce: echoed,
                    observation,
                },
            ) => {
                ensure!(
                    identity == worker && echoed == nonce,
                    "foreign native source resolution reply"
                );
                let Some(observation) = observation else {
                    return Ok(Err(anyhow::anyhow!(
                        "native source resolution refused or uncertain"
                    )));
                };
                observation.begin.validate()?;
                ensure!(
                    observation.begin.metadata.operation_id == begin_operation
                        && observation.completion.is_some(),
                    "native source resolution phase differs"
                );
                let CatalogOperation::BeginIndexSourceChange { plan, .. } =
                    &observation.begin.request.operation
                else {
                    anyhow::bail!("native source begin required");
                };
                ensure!(
                    plan.registration.binding == worker.project,
                    "native source resolution backing changed"
                );
                if let Some(completion) = &observation.completion {
                    let _ = self.gate.reconcile_catalog_snapshot(
                        observation.begin.request.key.namespace,
                        completion.catalog_revision,
                    );
                }
                Ok(Ok(Exchange::SourceChangeResolved(observation)))
            }
            (
                Expected::Admin {
                    worker,
                    caller,
                    nonce,
                },
                Reply::AdminGrant {
                    identity,
                    nonce: echoed,
                    grant,
                },
            ) => {
                ensure!(
                    identity == worker && echoed == nonce,
                    "foreign native administrative grant reply"
                );
                let Some(grant) = grant else {
                    return Ok(Err(anyhow::anyhow!("native administrative grant refused")));
                };
                ensure!(
                    grant.protocol == PROTOCOL_VERSION
                        && grant.identity == worker
                        && grant.caller == caller
                        && grant.scope.is_none()
                        && (1..=MAX_GRANT_TTL_MS).contains(&grant.ttl_ms),
                    "foreign native administrative grant payload"
                );
                Ok(Ok(Exchange::AdminGrant(grant)))
            }
            (Expected::Install(ticket), Reply::SelectionScopeInstalled { identity, lease }) => {
                ensure!(
                    identity == ticket.worker()
                        && Some(lease)
                            == airk_host::project_protocol::SelectionLease::of(&ticket.scope()),
                    "foreign native selection installation reply"
                );
                if let Err(error) = self
                    .gate
                    .acknowledge_install(ticket, identity, ticket.scope())
                {
                    // A selection revoked while this installation was in flight
                    // settled the exchange; its RevokeScope prunes the worker.
                    if self.gate.selection_install_revoked(&ticket) {
                        return Ok(Err(
                            error.context("native selection revoked during installation")
                        ));
                    }
                    return Err(error.context("native scope installation acknowledgement could not settle; worker retirement required"));
                }
                Ok(Ok(Exchange::Installed))
            }
            (
                Expected::RevokeSelection { worker, scope },
                Reply::SelectionScopeRevoked { identity, lease },
            ) => {
                ensure!(
                    identity == worker
                        && Some(lease) == airk_host::project_protocol::SelectionLease::of(&scope),
                    "foreign native selection revocation reply"
                );
                Ok(self
                    .gate
                    .record_selection_revoked(identity, scope)
                    .map(|_| Exchange::Revoked))
            }
            (Expected::Revoke { ticket, target }, Reply::ScopeRevoked { identity, scope }) => {
                ensure!(
                    identity == target.worker && scope == target.scope,
                    "foreign native scope revocation reply"
                );
                Ok(self
                    .gate
                    .record_revoked(&ticket, identity, scope)
                    .map(|_| Exchange::Revoked))
            }
            (
                Expected::Grant {
                    worker,
                    scope,
                    caller,
                },
                Reply::Grant { grant },
            ) => {
                ensure!(
                    grant.protocol == PROTOCOL_VERSION
                        && grant.identity == worker
                        && grant.scope == Some(scope)
                        && grant.caller == caller
                        && (1..=MAX_GRANT_TTL_MS).contains(&grant.ttl_ms),
                    "foreign native scoped grant reply"
                );
                Ok(Ok(Exchange::Grant(grant)))
            }
            _ => anyhow::bail!("unidentifiable native catalog reply"),
        }
    }
}
impl ChildWorker {
    fn settle_catalog_reply(&mut self, reply: Reply) -> Result<Result<Exchange>> {
        let pending = self
            .catalog_pending
            .take()
            .context("catalog exchange missing")?;
        match pending.accept(reply) {
            Ok(result) => Ok(result),
            Err(error) => {
                self.catalog_quarantined = true;
                Err(error)
            }
        }
    }
    fn catalog_transport_error(&mut self, error: anyhow::Error) -> anyhow::Error {
        if self.child.in_process() && clean_disconnected_exit(&mut self.child, &error) {
            // Catalog traffic can meet a clean idle exit before the next
            // supervisor poll. Let the existing reap path close the scope.
            return error.context(ConnectionSetupPending::Draining);
        }
        error
    }

    pub(super) fn idle_retiring(&self) -> bool {
        self.scope
            .as_ref()
            .is_some_and(|scope| scope.idle.retiring())
    }

    pub(super) fn resume_resident(&self) -> Result<()> {
        ensure!(
            self.scope.as_ref().is_none_or(|scope| scope.idle.reuse()),
            ConnectionSetupPending::Draining
        );
        Ok(())
    }

    pub(super) fn catalog_poll_ready(&mut self) -> Result<bool> {
        if self.exiting
            || self
                .scope
                .as_ref()
                .is_some_and(|scope| scope.idle.has_offer_or_exit())
        {
            return Ok(false);
        }
        if self
            .read_settlement
            .as_ref()
            .is_some_and(ReadSettlement::control_pending)
        {
            return Ok(false);
        }
        ensure!(
            !self.catalog_quarantined,
            "native catalog control quarantined"
        );
        if self.catalog_pending.is_none() {
            return Ok(true);
        }
        match self.output.try_recv() {
            Ok(reply) => {
                let _settled = self.settle_catalog_reply(reply)?;
                Ok(true)
            }
            Err(mpsc::TryRecvError::Empty) => Ok(false),
            Err(error @ mpsc::TryRecvError::Disconnected) => {
                let error = anyhow::Error::new(error)
                    .context("native catalog control closed with unknown outcome");
                let error = self.catalog_transport_error(error);
                self.catalog_quarantined = !error.is::<ConnectionSetupPending>();
                Err(error)
            }
        }
    }
    pub(super) fn require_catalog_ready(&mut self) -> Result<()> {
        ensure!(!self.exiting, "native worker resources are draining");
        ensure!(
            self.catalog_poll_ready()?,
            "native catalog exchange still pending"
        );
        Ok(())
    }
    fn catalog_exchange(
        &mut self,
        command: WorkerCommand,
        gate: &NativeCatalogAdmission,
        expected: Expected,
    ) -> Result<Exchange> {
        ensure!(
            self.read_settlement.is_none(),
            "native read worker is retiring"
        );
        self.resume_resident()?;
        self.require_catalog_ready()?;
        let scoped_setup = matches!(&expected, Expected::Install(_) | Expected::Grant { .. });
        self.catalog_gate = Some(gate.clone());
        self.catalog_pending = Some(Pending {
            gate: gate.clone(),
            expected,
        });
        if let Err(error) = self
            .input
            .as_mut()
            .context("project input missing")?
            .send(command)
        {
            let error = self.catalog_transport_error(error.into());
            self.catalog_quarantined = !error.is::<ConnectionSetupPending>();
            return Err(error);
        }
        let reply = self
            .output
            .recv_timeout(Duration::from_secs(3))
            .context("native catalog exchange outcome unknown")
            .map_err(|error| {
                let error = if scoped_setup {
                    // A closed, cleanly exited owner can no longer use an
                    // installed scope or deliver the grant. No query was sent.
                    // Keep the pending exchange until the owner is reaped.
                    self.catalog_transport_error(error)
                } else {
                    error
                };
                if let Some(identity) = self.identity {
                    trace_worker_control_failure(identity.project, "catalog reply", &error);
                }
                error
            })?;
        self.settle_catalog_reply(reply)
            .flatten()
            .inspect_err(|error| {
                if let Some(identity) = self.identity {
                    trace_worker_control_failure(identity.project, "catalog settlement", error);
                }
            })
    }
}

fn expires_unix_ms(expires: Instant) -> Result<u64> {
    let remaining = expires
        .checked_duration_since(Instant::now())
        .context("native scope lease expired")?;
    let value = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .checked_add(remaining)
        .context("native scope expiry overflow")?
        .as_millis();
    u64::try_from(value).context("native scope expiry overflow")
}
fn confirmed_reap(
    gate: &NativeCatalogAdmission,
    workers: &BTreeMap<ProjectBinding, ChildWorker>,
    root: &Path,
    worker: WorkerIdentity,
    may_allocate: bool,
) -> Result<bool> {
    if gate.worker_was_reaped(worker)? {
        return Ok(true);
    }
    if workers.contains_key(&worker.project) || !may_allocate {
        return Ok(false);
    }
    // Actual native owner exclusion, after existing predecessor exclusion,
    // proves the old scope cannot still be served. A missing map/EOF alone does not.
    let Ok(_exclusion) = ProjectLease::acquire(root, worker.project) else {
        return Ok(false);
    };
    gate.observe_worker_reaped(worker)?;
    Ok(true)
}

/// Revocation may arrive after the owner agreed to leave but before its
/// ordinary reap. A live owner instead withdraws the provisional offer and
/// acknowledges the ordinary scope command.
fn revocation_by_exit(
    gate: &NativeCatalogAdmission,
    workers: &mut BTreeMap<ProjectBinding, ChildWorker>,
    drains: &mut WorkerResourceDrains,
    root: &Path,
    worker: WorkerIdentity,
    may_allocate: bool,
) -> Result<bool> {
    if confirmed_reap(gate, workers, root, worker, may_allocate)? {
        return Ok(true);
    }
    if let Some(current) = workers.get(&worker.project) {
        ensure!(
            current.identity == Some(worker),
            "native revocation worker changed"
        );
        if current.resume_resident().is_ok() {
            return Ok(false);
        }
        begin_worker_exit(workers, worker.project, drains)?;
    }
    if confirmed_reap(gate, workers, root, worker, may_allocate)? {
        return Ok(true);
    }
    if drains.contains(worker) {
        return Err(WorkerDrainPending.into());
    }
    Ok(false)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute(
    bound: &mut Option<NativeCatalogAdmission>,
    gate: NativeCatalogAdmission,
    operation: Operation,
    workers: &mut BTreeMap<ProjectBinding, ChildWorker>,
    registry: &mut Option<ServiceRegistry>,
    root: &Path,
    instance: Incarnation,
    may_allocate: bool,
    backoff: &mut BTreeMap<ProjectBinding, (Instant, u32)>,
    admission: WorkerAdmission<'_>,
    hooks: crate::project_worker::Hooks,
) -> Result<Response> {
    gate.require_service(instance)?;
    // Before attaching a new empty authority ledger, the existing owner must
    // prove predecessor project and descendant drain and endpoint cleanup.
    // The caller retries only this typed pre-effect condition while this same
    // Supervisor keeps its recovery loop alive; no listener/Ready is published.
    if matches!(operation, Operation::Attach) {
        ensure!(may_allocate, NativePredecessorsPending);
    }
    if let Some(previous) = bound.as_ref() {
        ensure!(previous.same_instance(&gate), "native catalog gate changed");
    } else {
        ensure!(
            matches!(operation, Operation::Attach),
            "native catalog port is not attached"
        );
        for worker in workers.values_mut() {
            let identity = worker.identity.context("project identity unavailable")?;
            gate.register_worker(identity)?;
            worker.catalog_gate = Some(gate.clone());
        }
        *bound = Some(gate.clone());
    }
    match operation {
        Operation::Attach => Ok(Response::Attached),
        Operation::ResolveSourceChange {
            project,
            begin_operation,
        } => {
            ensure!(
                may_allocate && admission.resources.running(project).is_none(),
                "native source owner still running work"
            );
            gate.require_worker_start(project)?;
            let registry = registry
                .as_ref()
                .context("native source registry unavailable")?;
            let before = registry.catalog_source_change_observation(begin_operation)?;
            if before.completion.is_some() {
                return Ok(Response::SourceChangeResolved(Box::new(before)));
            }
            let CatalogOperation::BeginIndexSourceChange { plan, .. } =
                &before.begin.request.operation
            else {
                anyhow::bail!("native source begin required");
            };
            ensure!(
                plan.registration.binding == project,
                "native source resolution backing changed"
            );
            let snapshot = registry
                .catalog_state()?
                .context("native source catalog unavailable")?;
            gate.begin_issue(snapshot.namespace, snapshot.revision)?;
            let registration = registry.get(project)?.registration;
            start_worker(
                workers,
                WorkerOwnerContext {
                    root,
                    instance,
                    gate: Some(&gate),
                    hooks,
                },
                registration,
                false,
                backoff,
                admission,
            )?;
            let worker = workers
                .get_mut(&project)
                .context("native source worker unavailable")?;
            let identity = worker
                .identity
                .context("native source worker identity unavailable")?;
            let nonce = new_instance_id()?;
            let Exchange::SourceChangeResolved(observation) = worker.catalog_exchange(
                WorkerCommand::ResolveSourceChange {
                    identity,
                    nonce,
                    begin_operation,
                },
                &gate,
                Expected::ResolveSourceChange {
                    worker: identity,
                    nonce,
                    begin_operation,
                },
            )?
            else {
                anyhow::bail!("native source resolution missing");
            };
            Ok(Response::SourceChangeResolved(observation))
        }
        Operation::FinishWorkerDrains { receipt } => {
            receipt.validate()?;
            gate.reconcile_terminal(&receipt.request, &receipt)?;
            if let Some(obligation) = &receipt.proof.worker_obligation {
                for worker in &obligation.workers {
                    ensure!(
                        receipt
                            .proof
                            .worker_confirmations
                            .iter()
                            .any(|confirmation| confirmation.worker == *worker),
                        "durable native worker proof missing"
                    );
                }
            }
            Ok(Response::Drained)
        }
        Operation::AdministrativeRead { project, demand } => {
            ensure!(
                may_allocate,
                "native administrative predecessor still draining"
            );
            gate.require_worker_start(project)?;
            let registry = registry
                .as_ref()
                .context("native administrative registry unavailable")?;
            let snapshot = registry
                .catalog_state()?
                .context("native administrative catalog unavailable")?;
            let issue = gate.begin_issue(snapshot.namespace, snapshot.revision)?;
            let registration = registry.get(project)?.registration;
            start_worker(
                workers,
                WorkerOwnerContext {
                    root,
                    instance,
                    gate: Some(&gate),
                    hooks,
                },
                registration,
                false,
                backoff,
                WorkerAdmission {
                    demand: Some(&demand),
                    ..admission
                },
            )?;
            let worker = workers
                .get_mut(&project)
                .context("native administrative worker unavailable")?;
            worker.require_catalog_ready()?;
            let identity = worker
                .identity
                .context("native administrative worker identity unavailable")?;
            gate.register_worker(identity)?;
            worker.catalog_gate = Some(gate.clone());
            let caller = local_ipc::caller_identity()?;
            let nonce = new_instance_id()?;
            let Exchange::AdminGrant(grant) = worker.catalog_exchange(
                WorkerCommand::GrantAdmin {
                    identity,
                    caller,
                    nonce,
                },
                &gate,
                Expected::Admin {
                    worker: identity,
                    caller,
                    nonce,
                },
            )?
            else {
                anyhow::bail!("native administrative grant missing");
            };
            gate.check_issue(issue)?;
            Ok(Response::AdministrativeRead(Box::new(
                NativeAdministrativeRead {
                    root: root.to_owned(),
                    gate,
                    issue,
                    role: worker.role.clone(),
                    grant,
                },
            )))
        }
        Operation::CaptureWorkers { ticket, backing } => {
            ensure!(may_allocate, "predecessor worker census still draining");
            admission.resources.forget_pending(backing);
            let mut census = Vec::new();
            if let Some(worker) = workers.get_mut(&backing) {
                let identity = worker
                    .identity
                    .context("native census worker identity unavailable")?;
                worker.catalog_gate = Some(gate.clone());
                census.push(identity);
            } else if admission.drains.for_project(backing).is_empty() {
                // Without a live or tracked stopping owner, prove the native
                // census empty through the writer lease.
                let _exclusion = ProjectLease::acquire(root, backing)?;
            }
            if let Some(grant) = admission.resources.running(backing)
                && !census.contains(&grant.identity)
            {
                census.push(grant.identity);
            }
            for identity in admission.drains.for_project(backing) {
                if !census.contains(&identity) {
                    census.push(identity);
                }
            }
            Ok(Response::Captured(Box::new(
                gate.capture_retirement_workers(&ticket, backing, census)?,
            )))
        }
        Operation::DrainWorker { ticket, worker } => {
            gate.require_worker_target(&ticket, worker)?;
            if !gate.worker_requires_resources_drain(worker)? {
                return Ok(Response::Drained);
            }
            if !confirmed_reap(&gate, workers, root, worker, may_allocate)? {
                // A stop already began on an earlier attempt: the in-process
                // owner is reaped by a later actor turn, never waited for here.
                if !workers.contains_key(&worker.project) && super::stopping_project(worker.project)
                {
                    return Err(anyhow::Error::new(WorkerDrainPending));
                }
                let current = workers
                    .get(&worker.project)
                    .context("native drain worker still unavailable")?;
                ensure!(
                    current.identity == Some(worker),
                    "native drain worker changed"
                );
                gate.begin_worker_drain(&ticket, worker)?;
                // Existing single ownership performs cooperative Stop, bounded
                // drain, contained termination and actual descendant reap.
                begin_worker_exit(workers, worker.project, admission.drains)?;
                if !gate.worker_was_reaped(worker)? && super::stopping_project(worker.project) {
                    return Err(anyhow::Error::new(WorkerDrainPending));
                }
            }
            ensure!(
                gate.worker_was_reaped(worker)?,
                "native worker drain incomplete"
            );
            if !admission.drains.contains(worker) {
                admission.drains.reserve_identity(worker)?;
                admission.drains.child_reaped(worker)?;
            }
            ensure!(
                admission.drains.ready(worker)?,
                "native worker exit pending"
            );
            gate.observe_worker_resources_drained(worker)?;
            poll_worker_exits(
                admission.drains,
                admission.resources,
                admission.policy,
                WorkerOwnerContext {
                    root,
                    instance,
                    gate: Some(&gate),
                    hooks,
                },
            )?;
            Ok(Response::Drained)
        }
        Operation::Connect {
            selection,
            look,
            lifetime,
            demand,
        } => {
            let preflight: Result<_> = (|| {
                ensure!(
                    !lifetime.is_zero() && lifetime <= Duration::from_secs(300),
                    "invalid native scoped connection budget"
                );
                ensure!(may_allocate, ConnectionSetupPending::Draining);
                let (namespace, catalog_revision) = match &selection {
                    // Exactly the grant's revision: never rolled forward (§3.2).
                    ConnectionSelection::Selection(request) => (
                        request.window_selection.namespace,
                        request.selection_ref.catalog_revision,
                    ),
                    ConnectionSelection::Open(request) => {
                        (request.namespace, request.selection_ref.catalog_revision)
                    }
                };
                let issue = gate.begin_issue(namespace, catalog_revision)?;
                let registry = registry.as_mut().context("catalog registry unavailable")?;
                // The rows are those of now. When they ask about a directory that the
                // look does not hold, they have changed since, and the caller looks
                // again.
                let authority = registry.with_look(&look, |registry| {
                    use airk_catalog_control::catalog_authority::{
                        build_open_read_authority, build_selection_read_authority,
                    };
                    Ok::<_, anyhow::Error>(match &selection {
                        ConnectionSelection::Selection(request) => BuiltAuthority::Selection(
                            build_selection_read_authority(registry, request)?,
                        ),
                        ConnectionSelection::Open(request) => {
                            BuiltAuthority::Open(build_open_read_authority(registry, request)?)
                        }
                    })
                })?;
                // The built authority's backing: the selected index's backing.
                let backing = authority.backing();
                let registration = registry.get(backing)?.registration;
                Ok((authority, issue, backing, registration))
            })();
            let (authority, issue, backing, registration) =
                preflight.inspect_err(|_| demand.withdraw())?;
            start_worker(
                workers,
                WorkerOwnerContext {
                    root,
                    instance,
                    gate: Some(&gate),
                    hooks,
                },
                registration,
                false,
                backoff,
                WorkerAdmission {
                    demand: Some(&demand),
                    ..admission
                },
            )?;
            let worker = workers
                .get_mut(&backing)
                .context("native scoped worker unavailable")?;
            ensure!(!worker.derived, "native scoped worker role changed");
            worker.require_catalog_ready()?;
            let identity = worker
                .identity
                .context("native scoped worker identity unavailable")?;
            gate.register_worker(identity)?;
            worker.catalog_gate = Some(gate.clone());
            // Reservation and actual private sends share this one actor turn.
            let expires = Instant::now() + lifetime;
            let ticket = match &authority {
                BuiltAuthority::Selection(authority) => {
                    gate.reserve_selection_scope(issue, identity, authority, expires)?
                }
                BuiltAuthority::Open(authority) => {
                    gate.reserve_open_scope(issue, identity, authority, expires)?
                }
            };
            if ticket.requires_install() {
                let command = match (authority, ticket.previous()) {
                    (BuiltAuthority::Selection(authority), previous) => {
                        WorkerCommand::InstallSelectionScope {
                            identity,
                            authority: Box::new(authority),
                            previous,
                            lease_generation: ticket.scope().lease_generation,
                            expires_unix_ms: expires_unix_ms(ticket.expires())?,
                        }
                    }
                    (BuiltAuthority::Open(authority), previous) => {
                        WorkerCommand::InstallOpenScope {
                            identity,
                            authority: Box::new(authority),
                            previous,
                            lease_generation: ticket.scope().lease_generation,
                            expires_unix_ms: expires_unix_ms(ticket.expires())?,
                        }
                    }
                };
                ensure!(
                    matches!(
                        worker.catalog_exchange(command, &gate, Expected::Install(ticket))?,
                        Exchange::Installed
                    ),
                    "native installation acknowledgement missing"
                );
            }
            gate.check_scope_issue(issue, identity, ticket.scope())?;
            let caller = local_ipc::caller_identity()?;
            let Exchange::Grant(grant) = worker.catalog_exchange(
                WorkerCommand::GrantScoped {
                    identity,
                    caller,
                    scope: ticket.scope(),
                },
                &gate,
                Expected::Grant {
                    worker: identity,
                    scope: ticket.scope(),
                    caller,
                },
            )?
            else {
                anyhow::bail!("native scoped grant missing")
            };
            Ok(Response::Connection(Box::new(ScopedConnectionDelivery {
                gate,
                issue,
                worker: identity,
                scope: ticket.scope(),
                response: ControlResponse::Connection {
                    role: worker.role.clone(),
                    grant,
                },
            })))
        }
        Operation::Revoke { ticket, target } => {
            gate.validate_target(&ticket, &target)?;
            // The fence retains its own confirmation even after the unclaimed
            // worker census has forgotten the reaped owner.
            if gate
                .confirmations(&ticket)?
                .iter()
                .any(|confirmation| confirmation.target == target)
            {
                return Ok(Response::Revoked);
            }
            if revocation_by_exit(
                &gate,
                workers,
                admission.drains,
                root,
                target.worker,
                may_allocate,
            )? {
                return Ok(Response::Revoked);
            }
            let worker = workers
                .get_mut(&target.worker.project)
                .context("native revocation target still unavailable")?;
            ensure!(
                worker.identity == Some(target.worker),
                "native revocation worker changed"
            );
            let command = WorkerCommand::RevokeScope {
                identity: target.worker,
                scope: target.scope,
            };
            ensure!(
                matches!(
                    worker.catalog_exchange(command, &gate, Expected::Revoke { ticket, target })?,
                    Exchange::Revoked
                ),
                "native revocation acknowledgement missing"
            );
            Ok(Response::Revoked)
        }
        Operation::RevokeSelection { worker, scope } => {
            // Absent: already pruned (acknowledged or reaped). Present and
            // live: refused, never revoked through this path.
            if !gate.selection_revocation_pending(worker, scope)?
                || revocation_by_exit(&gate, workers, admission.drains, root, worker, may_allocate)?
            {
                return Ok(Response::Revoked);
            }
            let child = workers
                .get_mut(&worker.project)
                .context("native selection revocation target still unavailable")?;
            ensure!(
                child.identity == Some(worker),
                "native selection revocation worker changed"
            );
            let command = WorkerCommand::RevokeScope {
                identity: worker,
                scope,
            };
            ensure!(
                matches!(
                    child.catalog_exchange(
                        command,
                        &gate,
                        Expected::RevokeSelection { worker, scope }
                    )?,
                    Exchange::Revoked
                ),
                "native selection revocation acknowledgement missing"
            );
            Ok(Response::Revoked)
        }
        Operation::Reaped { worker } => Ok(Response::Reaped(confirmed_reap(
            &gate,
            workers,
            root,
            worker,
            may_allocate,
        )?)),
    }
}

#[cfg(test)]
mod install_recovery_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Result<(
        NativeCatalogAdmission,
        WorkerIdentity,
        ScopedReadRef,
        Incarnation,
    )> {
        use airk_core::{index_catalog::*, scoped_reads::SourceDescriptor};
        let worker = WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([2; 16]),
            project: airk_core::identity::Sha256Digest::from_bytes([3; 32]),
            fencing_generation: 1,
        };
        let gate = NativeCatalogAdmission::new(
            worker.service,
            Incarnation::from_bytes([4; 16]),
            airk_core::index_catalog::CatalogRevision::INITIAL,
            1,
        )?;
        let index_id = IndexId::from_identity(Incarnation::from_bytes([5; 16]));
        let project_id = QueryProjectId::from_identity(Incarnation::from_bytes([10; 16]));
        let source = SourceRootId::from_identity(Incarnation::from_bytes([11; 16]));
        let selection = airk_core::scoped_reads::SelectionScopeRef {
            owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
            grant_nonce: Incarnation::from_bytes([6; 16]),
            service_instance: worker.service,
            scope_identity: airk_core::identity::Sha256Digest::from_bytes([7; 32]),
            catalog_revision: CatalogRevision::INITIAL,
        };
        let authority = airk_kernel::scoped_reads::SelectionReadAuthority {
            schema: 2,
            backing: worker.project,
            index_id,
            project_ids: vec![project_id],
            selection,
            arms: vec![(
                project_id,
                airk_core::scoped_reads::ReadArm::below(airk_core::location_selection::Location {
                    index_id,
                    source_root_id: source,
                    path: String::new(),
                }),
            )],
            exclude: Vec::new(),
            withheld: Vec::new(),
            availability_revision: None,
            scope: airk_core::identity::Sha256Digest::from_bytes([13; 32]),
            sources: vec![SourceDescriptor {
                source_root_id: source,
                original_root: airk_host::test_support::temp_base()?
                    .to_string_lossy()
                    .into_owned(),
            }],
            membership_revisions: vec![(project_id, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        };
        gate.register_selection(&selection)?;
        gate.register_worker(worker)?;
        let issue = gate.begin_issue(Incarnation::from_bytes([4; 16]), CatalogRevision::INITIAL)?;
        let installed = gate.reserve_selection_scope(
            issue,
            worker,
            &authority,
            Instant::now() + Duration::from_secs(60),
        )?;
        let scope = installed.scope();
        gate.acknowledge_install(installed, worker, scope)?;
        Ok((gate, worker, scope, Incarnation::from_bytes([8; 16])))
    }
    fn grant(worker: WorkerIdentity, scope: ScopedReadRef, caller: Incarnation) -> ConnectionGrant {
        ConnectionGrant {
            protocol: PROTOCOL_VERSION,
            identity: worker,
            caller,
            token: airk_core::identity::Sha256Digest::from_bytes([9; 32]),
            ttl_ms: 15_000,
            client: airk_core::usage::ClientFamily::Unknown,
            scope: Some(scope),
        }
    }
    fn delivery(
        gate: &NativeCatalogAdmission,
        worker: WorkerIdentity,
        scope: ScopedReadRef,
        caller: Incarnation,
    ) -> Result<ScopedConnectionDelivery> {
        let issue = gate.begin_issue(
            Incarnation::from_bytes([4; 16]),
            airk_core::index_catalog::CatalogRevision::INITIAL,
        )?;
        Ok(ScopedConnectionDelivery {
            gate: gate.clone(),
            issue,
            worker,
            scope,
            response: ControlResponse::Connection {
                role: protocol::role(worker.worker),
                grant: grant(worker, scope, caller),
            },
        })
    }
    fn close(
        gate: &NativeCatalogAdmission,
        _scope: ScopedReadRef,
    ) -> Result<airk_catalog_control::catalog_admission::FencePlan> {
        let request = airk_core::catalog_management::CatalogRequest {
            caller: Incarnation::from_bytes([8; 16]),
            key: airk_core::service::RequestKey {
                namespace: Incarnation::from_bytes([4; 16]),
                epoch: 1,
                nonce: Incarnation::from_bytes([12; 16]),
            },
            expected_catalog_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            operation: airk_core::catalog_management::CatalogOperation::DeleteProject {
                id: airk_core::index_catalog::QueryProjectId::from_identity(
                    Incarnation::from_bytes([10; 16]),
                ),
                expected_definition_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
                expected_scope_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
                expected_defaults_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            },
        };
        gate.close_request_admission(&request)
    }
    #[test]
    fn actual_connection_queue_refusal_is_retryable_only_before_acceptance() -> Result<()> {
        let (gate, _, _, _) = fixture()?;
        let (sender, receiver) = mpsc::sync_channel(0);
        let owner = Arc::new(sender);
        let handle = CatalogControlHandle {
            sender: Arc::downgrade(&owner),
            gate,
            source: None,
        };
        let read = ResidentRead::new(Duration::from_secs(5));
        let connect = || Operation::Connect {
            selection: ConnectionSelection::Open(Box::new(OpenConnectRequest {
                selection_ref: airk_core::scoped_reads::SelectionScopeRef {
                    owner: airk_core::scoped_reads::SelectionOwnerKind::Agent,
                    grant_nonce: Incarnation::from_bytes([13; 16]),
                    service_instance: Incarnation::from_bytes([1; 16]),
                    scope_identity: airk_core::identity::Sha256Digest::from_bytes([7; 32]),
                    catalog_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
                },
                namespace: Incarnation::from_bytes([4; 16]),
                index_id: airk_core::index_catalog::IndexId::from_identity(
                    Incarnation::from_bytes([5; 16]),
                ),
                member: None,
            })),
            look: Look::default(),
            lifetime: Duration::from_secs(300),
            demand: read.demand(),
        };
        let rejected = handle
            .call(connect())
            .err()
            .context("full queue must reject")?;
        assert!(rejected.is::<ConnectionSetupPending>());
        assert_eq!(
            rejected
                .downcast_ref::<ConnectionSetupPending>()
                .unwrap()
                .code(),
            "catalog_connection_busy"
        );
        let other = handle
            .call(Operation::Attach)
            .err()
            .context("full queue must reject Attach")?;
        assert!(
            !other.is::<ConnectionSetupPending>(),
            "other actor operations gain no replay permission"
        );
        drop(receiver);
        let closed = handle
            .call(connect())
            .err()
            .context("closed queue must reject")?;
        assert!(
            !closed.is::<ConnectionSetupPending>(),
            "a disconnected owner is not known busy"
        );
        Ok(())
    }
    #[test]
    fn revocation_of_an_idle_exit_waits_for_the_catalog_reap() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        let (gate, identity, selection_scope, _) = fixture()?;
        let scope = crate::worker_scope::WorkerScope::new();
        let mut workers = BTreeMap::new();
        let (mut worker, release) =
            super::super::tests::held_thread_owner(&root, identity, scope.clone())?;
        worker.catalog_gate = Some(gate.clone());
        workers.insert(identity.project, worker);
        let read = ResidentRead::new(Duration::from_secs(5));
        scope.idle.publish(Some(Instant::now()));
        assert!(scope.idle.offer(read.demand()));
        assert!(scope.idle.consider(|| true));
        let plan = close(&gate, selection_scope)?;
        assert!(
            plan.targets.is_empty(),
            "installed selections have only local revocations"
        );
        assert!(gate.selection_revocation_pending(identity, selection_scope)?);

        let mut drains = WorkerResourceDrains::default();
        let refused = revocation_by_exit(&gate, &mut workers, &mut drains, &root, identity, true)
            .expect_err("revocation acknowledged before real exit");
        assert!(refused.is::<WorkerDrainPending>());
        assert!(workers.is_empty());
        assert!(super::super::stopping_project(identity.project));
        assert!(!gate.worker_was_reaped(identity)?);

        release.send(())?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !gate.worker_was_reaped(identity)? {
            super::super::poll_stopping_owners(&mut drains, Instant::now());
            ensure!(
                Instant::now() < deadline,
                "revocation never saw the owner reap"
            );
            std::thread::yield_now();
        }
        assert!(revocation_by_exit(
            &gate,
            &mut workers,
            &mut drains,
            &root,
            identity,
            true
        )?);
        drains.mark_released(identity)?;
        gate.with_unclaimed_resource_owner(identity, || drains.remove_completed(identity))?;
        assert!(!gate.worker_was_reaped(identity)?);
        let mut bound = Some(gate.clone());
        let (log, _guard) = airk_host::service_logs::Log::start(root.clone(), identity.service);
        let policy = Mutex::new(Broker::new(
            identity.service,
            airk_kernel::service_broker::BrokerLimits::service(),
        )?);
        let mut resources =
            airk_kernel::service_resources::Resources::new(Default::default(), 8, Some(16 << 30))?;
        let result = execute(
            &mut bound,
            gate,
            Operation::RevokeSelection {
                worker: identity,
                scope: selection_scope,
            },
            &mut workers,
            &mut None,
            &root,
            identity.service,
            true,
            &mut BTreeMap::new(),
            WorkerAdmission {
                log: &log,
                policy: &policy,
                resources: &mut resources,
                drains: &mut drains,
                pressure: &mut Pressure::default(),
                demand: None,
            },
            crate::runtime_metadata::project_worker_hooks(),
        )?;
        assert!(matches!(result, Response::Revoked));
        Ok(())
    }

    #[test]
    fn catalog_disconnect_distinguishes_clean_exit_from_an_unknown_outcome() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        let (gate, identity, scope, _) = fixture()?;
        let (mut worker, release) = super::super::tests::held_thread_owner(
            &root,
            identity,
            crate::worker_scope::WorkerScope::new(),
        )?;

        release.send(())?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while worker.child.try_wait()?.is_none() {
            ensure!(Instant::now() < deadline, "fixture owner did not exit");
            std::thread::yield_now();
        }
        worker.catalog_pending = Some(Pending {
            gate: gate.clone(),
            expected: Expected::RevokeSelection {
                worker: identity,
                scope,
            },
        });

        let closed = worker.catalog_poll_ready().unwrap_err();
        assert!(matches!(
            closed.downcast_ref(),
            Some(ConnectionSetupPending::Draining)
        ));
        assert!(!worker.catalog_quarantined);
        assert!(worker.catalog_pending.is_some());
        assert!(!gate.worker_was_reaped(identity)?);

        // A wrong reply remains permanent even with an already clean exit.
        assert!(
            !worker
                .catalog_transport_error(anyhow::anyhow!("invalid native reply"))
                .is::<ConnectionSetupPending>()
        );
        worker.exiting = true;
        assert!(!worker.catalog_poll_ready()?);
        Ok(())
    }

    #[test]
    fn missing_scoped_grant_after_clean_exit_is_setup_draining() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        for scoped_setup in [true, false] {
            let (gate, identity, scope, caller) = fixture()?;
            let (mut worker, release) = super::super::tests::held_thread_owner(
                &root,
                identity,
                crate::worker_scope::WorkerScope::new(),
            )?;
            let (input, mut commands) = crate::worker_transport::channel(1);
            worker.input = Some(Box::new(input));
            let (replies, output) = mpsc::sync_channel(1);
            worker.output = output;
            let (command, expected) = if scoped_setup {
                (
                    WorkerCommand::GrantScoped {
                        identity,
                        caller,
                        scope,
                    },
                    Expected::Grant {
                        worker: identity,
                        scope,
                        caller,
                    },
                )
            } else {
                (
                    WorkerCommand::RevokeScope { identity, scope },
                    Expected::RevokeSelection {
                        worker: identity,
                        scope,
                    },
                )
            };
            std::thread::scope(|threads| -> Result<()> {
                let peer = threads.spawn(move || -> Result<()> {
                    assert!(match commands.recv()? {
                        Some(WorkerCommand::GrantScoped { .. }) => scoped_setup,
                        Some(WorkerCommand::RevokeScope { .. }) => !scoped_setup,
                        _ => false,
                    });
                    release.send(())?;
                    drop(replies);
                    Ok(())
                });
                let error = worker
                    .catalog_exchange(command, &gate, expected)
                    .err()
                    .context("the peer sent no reply")?;
                peer.join().expect("join command peer")?;
                assert_eq!(
                    error
                        .downcast_ref::<ConnectionSetupPending>()
                        .map(|state| state.code()),
                    scoped_setup.then_some(ConnectionSetupPending::Draining.code()),
                );
                assert!(error.is::<mpsc::RecvTimeoutError>());
                assert!(worker.catalog_pending.is_some());
                assert!(!gate.worker_was_reaped(identity)?);
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn actual_actor_handoff_refuses_close_between_connection_build_and_send() -> Result<()> {
        let (gate, worker, scope, caller) = fixture()?;
        let built = delivery(&gate, worker, scope, caller)?;
        let (send, receive) = mpsc::sync_channel(1);
        close(&gate, scope)?;
        send_reply(&send, Ok(Response::Connection(Box::new(built))));
        assert!(
            matches!(receive.try_recv(), Ok(Err(_))),
            "closed authority handed off a connection bearer"
        );
        Ok(())
    }
    #[test]
    fn administrative_reply_requires_exact_nonce_identity_and_private_scope_none() -> Result<()> {
        let (gate, worker, scope, caller) = fixture()?;
        let nonce = Incarnation::from_bytes([41; 16]);
        let pending = || Pending {
            gate: gate.clone(),
            expected: Expected::Admin {
                worker,
                caller,
                nonce,
            },
        };
        let mut credential = grant(worker, scope, caller);
        credential.scope = None;
        assert!(matches!(
            pending().accept(Reply::AdminGrant {
                identity: worker,
                nonce,
                grant: Some(credential)
            })??,
            Exchange::AdminGrant(_)
        ));
        assert!(
            pending()
                .accept(Reply::AdminGrant {
                    identity: worker,
                    nonce: Incarnation::from_bytes([42; 16]),
                    grant: None
                })
                .is_err()
        );
        let mut foreign = worker;
        foreign.worker = Incarnation::from_bytes([43; 16]);
        assert!(
            pending()
                .accept(Reply::AdminGrant {
                    identity: foreign,
                    nonce,
                    grant: None
                })
                .is_err()
        );
        assert!(
            pending()
                .accept(Reply::AdminGrant {
                    identity: worker,
                    nonce,
                    grant: Some(grant(worker, scope, caller))
                })
                .is_err()
        );
        assert!(
            pending()
                .accept(Reply::AdminGrant {
                    identity: worker,
                    nonce,
                    grant: None
                })?
                .is_err()
        );
        assert!(
            pending().accept(Reply::Failed).is_err(),
            "an unidentifiable refusal must quarantine instead of consuming a future reply"
        );
        Ok(())
    }
    #[test]
    fn closed_handoff_receiver_does_not_roll_back_accepted_installation() -> Result<()> {
        let (gate, worker, scope, caller) = fixture()?;
        let built = delivery(&gate, worker, scope, caller)?;
        let issue = built.issue;
        let (send, receive) = mpsc::sync_channel(1);
        drop(receive);
        send_reply(&send, Ok(Response::Connection(Box::new(built))));
        gate.check_scope_issue(issue, worker, scope)?;
        let built = delivery(&gate, worker, scope, caller)?;
        let (send, receive) = tokio::sync::oneshot::channel();
        drop(receive);
        built.handoff_native(send);
        gate.check_scope_issue(issue, worker, scope)?;
        Ok(())
    }
    #[test]
    fn actual_private_frame_grant_handler_retains_full_scope_and_refuses_foreign_lease_ttl_or_reply_kind()
    -> Result<()> {
        let (gate, worker, scope, caller) = fixture()?;
        let mut frame = Vec::new();
        service_ipc::write_frame(
            &mut frame,
            &Reply::Grant {
                grant: grant(worker, scope, caller),
            },
        )?;
        let observed = service_ipc::read_frame::<_, Reply>(&mut std::io::Cursor::new(frame))?
            .context("missing private fixture reply")?;
        let pending = Pending {
            gate: gate.clone(),
            expected: Expected::Grant {
                worker,
                scope,
                caller,
            },
        };
        assert!(
            matches!(pending.accept(observed)??,Exchange::Grant(value) if value.scope==Some(scope))
        );
        for mutate in 0..4 {
            let mut value = grant(worker, scope, caller);
            match mutate {
                0 => value.scope.as_mut().unwrap().lease_generation += 1,
                1 => value.ttl_ms = MAX_GRANT_TTL_MS + 1,
                2 => value.identity.fencing_generation += 1,
                _ => value.caller = Incarnation::from_bytes([10; 16]),
            }
            let pending = Pending {
                gate: gate.clone(),
                expected: Expected::Grant {
                    worker,
                    scope,
                    caller,
                },
            };
            assert!(pending.accept(Reply::Grant { grant: value }).is_err());
        }
        let pending = Pending {
            gate,
            expected: Expected::Grant {
                worker,
                scope,
                caller,
            },
        };
        assert!(pending.accept(Reply::Renewed).is_err());
        Ok(())
    }
    #[test]
    fn weak_control_port_cannot_retain_owner_or_replay_after_supervisor_queue_closes() -> Result<()>
    {
        let (gate, _, _, _) = fixture()?;
        let (sender, receiver) = mpsc::sync_channel::<Envelope>(1);
        let owner = Arc::new(sender);
        let handle = CatalogControlHandle {
            sender: Arc::downgrade(&owner),
            gate,
            source: None,
        };
        drop(owner);
        assert!(handle.call(Operation::Attach).is_err());
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        Ok(())
    }
}

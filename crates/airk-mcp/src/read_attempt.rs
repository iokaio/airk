// SPDX-License-Identifier: Apache-2.0
//! One logical read's original deadline, cancellation and selection retry credit.
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

pub(crate) mod lexical_repair;
mod member;
pub use lexical_repair::LexicalRepairOrigin;
pub use member::MemberReadCapture;

const SELECTION_WAIT: Duration = Duration::from_millis(50);
pub type StatusPhaseObserver = Arc<dyn Fn(&'static str) + Send + Sync>;
pub type WorkerReapObserver =
    Arc<dyn Fn(airk_core::service::WorkerIdentity) -> anyhow::Result<bool> + Send + Sync>;
pub type WorkerSettlementRequester =
    Arc<dyn Fn(airk_core::service::WorkerIdentity) -> anyhow::Result<()> + Send + Sync>;

/// Opaque native policy custody. Implementations fence the ACTUAL nonblocking
/// delivery poll, not a preceding boolean probe. Never own the context/container.
pub trait ReadDeliveryGuard: Send + Sync {
    fn bindings_digest(&self) -> airk_core::identity::Sha256Digest;
    /// Final raw-I/O cut only: MUST NOT acquire Store, native gates or lifecycle.
    fn check_live(&self) -> std::io::Result<()> {
        Ok(())
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> std::task::Poll<std::io::Result<usize>>,
    ) -> std::task::Poll<std::io::Result<usize>>;
}
pub type ReadDeliveryGuardFactory =
    Arc<dyn Fn(&ReadAttemptContext) -> anyhow::Result<Arc<dyn ReadDeliveryGuard>> + Send + Sync>;
#[derive(Default)]
struct DeliveryCustody(std::sync::Mutex<Option<Arc<dyn ReadDeliveryGuard>>>);
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReadSourceGuardKind {
    Epoch,
    Selection,
}
/// Minted only by a native admission owner from actual opaque custody.
pub trait ReadSourceDeliveryGuard: Send + Sync {
    fn kind(&self) -> ReadSourceGuardKind;
    fn identity(&self) -> airk_core::identity::Sha256Digest;
    fn check(&self) -> std::io::Result<()>;
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> std::task::Poll<std::io::Result<usize>>,
    ) -> std::task::Poll<std::io::Result<usize>>;
}
#[derive(Default)]
struct SourceCustody(std::sync::Mutex<Vec<Arc<dyn ReadSourceDeliveryGuard>>>);

#[derive(Default)]
struct LifetimeGuards(std::sync::Mutex<Vec<Arc<dyn std::any::Any + Send + Sync>>>);

type DeliveryDiagnostic = Box<dyn FnOnce() + Send>;
#[derive(Default)]
struct DeliveryDiagnostics(std::sync::Mutex<Option<DeliveryDiagnostic>>);

#[derive(Debug)]
pub(crate) struct ReadAttemptClosed;
impl std::fmt::Display for ReadAttemptClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("native read allowance expired before handler admission")
    }
}
impl std::error::Error for ReadAttemptClosed {}

/// What the owner of an agent's client configured it to read. A transport takes
/// it from the connection, never from what an agent sends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentSelection {
    /// A folder or group. It is used or refused, never replaced.
    pub scope: Option<String>,
    /// The working folders, whose saved default applies without a scope.
    pub workspaces: Vec<String>,
}

#[derive(Clone)]
pub struct ReadAttemptContext {
    tool_settings: Arc<OnceLock<Arc<airk_core::agent_assist::settings::AssistSettings>>>,
    request_id: Option<airk_core::identity::Incarnation>,
    wire_attempt: Option<airk_core::read_attempt::ReadAttemptBudget>,
    wire_deadline: Option<Instant>,
    deadline: Instant,
    canceled: CancellationToken,
    retry_spent: Arc<AtomicBool>,
    remote_admission: bool,
    selection_refused: Arc<AtomicBool>,
    handler_started: Arc<AtomicBool>,
    native_retry_deadline: Option<Instant>,
    lifetime_guards: Arc<LifetimeGuards>,
    delivery_diagnostics: Arc<DeliveryDiagnostics>,
    delivery_custody: Arc<DeliveryCustody>,
    delivery_factory: Option<ReadDeliveryGuardFactory>,
    source_custody: Arc<SourceCustody>,
    worker_reap_observer: Option<WorkerReapObserver>,
    worker_settlement_requester: Option<WorkerSettlementRequester>,
    native_unsettled: Arc<AtomicBool>,
    read_ceiling: Duration,
    member_capture: Option<Arc<MemberReadCapture>>,
    status_observer: Option<StatusPhaseObserver>,
    agent_selection: AgentSelection,
    standalone_lexical_repair: Option<Arc<lexical_repair::StandaloneLexicalRepair>>,
    lexical_repair_selection: Option<(
        airk_core::scoped_reads::SelectionScopeRef,
        airk_core::index_catalog::IndexId,
    )>,
    claimed_lexical_repair: Option<Arc<lexical_repair::ClaimedLexicalRepair>>,
}

/// The time limit of the evidence operation that the named tool runs, or none
/// for a tool that runs no evidence operation.
pub fn evidence_limit(tool: &str) -> Option<Duration> {
    use airk_core::{agent_tools, evidence_read, tool_names};
    match tool_names::operation(tool) {
        "find_code" => Some(evidence_read::SEARCH_TIME_MS),
        agent_tools::SEARCH if tool == agent_tools::SEARCH => Some(evidence_read::SEARCH_TIME_MS),
        agent_tools::MAP_CHANGE | agent_tools::RELATED_CODE => Some(evidence_read::MAP_TIME_MS),
        "overview" | agent_tools::PROJECT_OVERVIEW => Some(evidence_read::OVERVIEW_TIME_MS),
        tool_names::READ_DOCUMENT | agent_tools::READ_SOURCE => Some(evidence_read::READ_TIME_MS),
        _ => None,
    }
    .map(Duration::from_millis)
}

impl ReadAttemptContext {
    pub fn new(deadline: Instant, canceled: CancellationToken) -> Self {
        Self {
            tool_settings: Arc::new(OnceLock::new()),
            request_id: None,
            wire_attempt: None,
            wire_deadline: None,
            deadline,
            canceled,
            retry_spent: Arc::new(AtomicBool::new(false)),
            remote_admission: false,
            selection_refused: Arc::new(AtomicBool::new(false)),
            handler_started: Arc::new(AtomicBool::new(false)),
            native_retry_deadline: None,
            lifetime_guards: Arc::new(LifetimeGuards::default()),
            delivery_diagnostics: Arc::new(DeliveryDiagnostics::default()),
            delivery_custody: Arc::new(DeliveryCustody::default()),
            delivery_factory: None,
            source_custody: Arc::new(SourceCustody::default()),
            worker_reap_observer: None,
            worker_settlement_requester: None,
            native_unsettled: Arc::new(AtomicBool::new(false)),
            read_ceiling: airk_core::read_attempt::MAX_READ_BUDGET,
            member_capture: None,
            status_observer: None,
            agent_selection: AgentSelection::default(),
            standalone_lexical_repair: None,
            lexical_repair_selection: None,
            claimed_lexical_repair: None,
        }
    }

    /// A transport's default attempt for one tool call, minted from now:
    /// Answer gets its own ceiling, every other tool keeps 125 s.
    pub fn for_tool(tool: &str, canceled: CancellationToken) -> Self {
        let ceiling = airk_core::read_attempt::read_budget_for_tool(tool);
        Self {
            read_ceiling: ceiling,
            ..Self::new(Instant::now() + ceiling, canceled)
        }
    }

    /// Available only to native M3 when an original parent wasn't supplied.
    /// Capture arrival and the default allowance from the same minting sample.
    pub fn for_standalone_tools_call(tool: &str, canceled: CancellationToken) -> Self {
        let arrival = Instant::now();
        let allowance = airk_core::read_attempt::read_budget_for_tool(tool);
        let mut context = Self::new(arrival + allowance, canceled).with_read_ceiling(allowance);
        if airk_core::tool_names::operation(tool) == "search" {
            context.standalone_lexical_repair = Some(Arc::new(
                lexical_repair::StandaloneLexicalRepair::new(arrival, allowance),
            ));
        }
        context
    }

    /// Retain at most one best-effort diagnostic until the transport flushes the
    /// response. The action may only enqueue diagnostic work without waiting.
    pub fn defer_delivery_diagnostic(&self, enqueue: impl FnOnce() + Send + 'static) {
        if let Ok(mut pending) = self.delivery_diagnostics.0.try_lock()
            && pending.is_none()
        {
            *pending = Some(Box::new(enqueue));
        }
    }

    /// Called by the transport after the complete response flush succeeds.
    pub fn complete_delivery(&self) {
        let pending = self
            .delivery_diagnostics
            .0
            .try_lock()
            .ok()
            .and_then(|mut pending| pending.take());
        if let Some(enqueue) = pending {
            enqueue();
        }
    }

    pub fn with_agent_selection(mut self, selection: AgentSelection) -> Self {
        self.agent_selection = selection;
        self
    }

    pub fn agent_selection(&self) -> &AgentSelection {
        &self.agent_selection
    }

    pub fn with_status_observer(mut self, observer: StatusPhaseObserver) -> Self {
        self.status_observer = Some(observer);
        self
    }

    pub(crate) fn status_observer(&self) -> Option<StatusPhaseObserver> {
        self.status_observer.clone()
    }

    pub fn with_member_capture(mut self, capture: Arc<MemberReadCapture>) -> Self {
        self.member_capture = Some(capture);
        self
    }

    pub fn member_capture(&self) -> Option<&Arc<MemberReadCapture>> {
        self.member_capture.as_ref()
    }

    pub fn can_bind_standalone_lexical_repair(&self) -> bool {
        self.standalone_lexical_repair.is_some()
            && self.lexical_repair_selection.is_none()
            && self.wire_attempt.is_none()
    }

    /// The service calls this once after singleton selection, before sending
    /// the existing native attempt. The actual redeemed scope is checked later.
    pub fn bind_standalone_lexical_repair(
        self,
        request_id: airk_core::identity::Incarnation,
        selection: airk_core::scoped_reads::SelectionScopeRef,
        index: airk_core::index_catalog::IndexId,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.can_bind_standalone_lexical_repair(),
            "standalone lexical repair requires a fresh singleton origin"
        );
        let mut context = self.with_request_id(request_id)?;
        context.lexical_repair_selection = Some((selection, index));
        Ok(context)
    }

    /// The selected frontend offers this at most once, using the scope of the
    /// exact worker connection and the ID already present on its emitted frame.
    pub fn take_lexical_repair_origin(
        &self,
        request_id: airk_core::identity::Incarnation,
        scope: airk_core::service::ScopedReadRef,
    ) -> Option<LexicalRepairOrigin> {
        if self.request_id != Some(request_id)
            || self.lexical_repair_selection != Some((scope.selection, scope.index_id))
            || self.wire_attempt.is_some()
            || self.canceled.is_cancelled()
        {
            return None;
        }
        self.standalone_lexical_repair
            .as_ref()?
            .offer(request_id, self.deadline, &self.canceled)
    }

    /// Accept private provenance only after native worker admission matches
    /// the exact frame and scope. Ordinary read cancellation is left intact.
    pub fn with_claimed_lexical_repair(mut self, origin: LexicalRepairOrigin) -> Self {
        if self.claimed_lexical_repair.is_none()
            && self.wire_attempt.is_some()
            && self.request_id == Some(origin.request_id())
            && self.is_live()
        {
            self.claimed_lexical_repair = origin.claim(self.deadline).map(Arc::new);
        }
        self
    }

    pub(crate) fn take_lexical_repair_admission(
        &self,
    ) -> Option<lexical_repair::LexicalRepairAdmission> {
        if !self.is_live() {
            return None;
        }
        self.claimed_lexical_repair
            .as_ref()?
            .take()?
            .narrow_to(self.deadline)
    }

    pub(crate) fn lexical_repair_cancellation(&self) -> Option<&CancellationToken> {
        self.claimed_lexical_repair
            .as_ref()
            .map(|claim| claim.cancellation())
    }

    /// A transport context minted before its body names the tool.
    pub fn for_transport(canceled: CancellationToken) -> Self {
        let ceiling = airk_core::read_attempt::MAX_READ_BUDGET;
        Self::new(Instant::now() + ceiling, canceled)
    }

    pub(crate) fn tool_settings(&self) -> Arc<airk_core::agent_assist::settings::AssistSettings> {
        self.tool_settings
            .get_or_init(airk_core::agent_assist::settings::current)
            .clone()
    }

    /// The review classifier and on-demand tools share this request's settings snapshot.
    pub fn review_test_path_pattern(&self) -> String {
        self.tool_settings()
            .workbench_review_test_path_pattern
            .clone()
    }

    /// Return the canonical refusal for a disabled explicit tool operation.
    pub fn tool_availability_refusal(&self, tool: &str) -> Option<rmcp::model::CallToolResult> {
        crate::tool_catalog::tool_availability_refusal(tool, || self.tool_settings())
    }

    /// Narrow this original attempt to the named tool's ceiling.
    pub fn for_call(self, tool: &str) -> Self {
        let ceiling = airk_core::read_attempt::read_budget_for_tool(tool);
        let limit = Instant::now() + ceiling;
        let context = if self.deadline > limit {
            self.narrowed(limit)
        } else {
            self
        };
        Self {
            read_ceiling: context.read_ceiling.min(ceiling),
            ..context
        }
    }

    /// Narrow this attempt to the time limit of the evidence operation that
    /// the named tool runs. Find and Read cannot change it, and it covers the
    /// whole call: each entry takes it once, before its first step, and every
    /// later step up to the last written byte shares the result. Any other tool
    /// keeps its attempt.
    pub fn within_operation(self, tool: &str) -> Self {
        match evidence_limit(tool) {
            Some(limit) => self.narrowed(Instant::now() + limit),
            None => self,
        }
    }

    /// The longest native attempt this context may mint for the wire
    /// (`airk_host::read_attempt::encode`).
    pub fn read_ceiling(&self) -> Duration {
        self.read_ceiling
    }

    /// Allow an attempt decoded from the wire to be re-encoded up to the
    /// ceiling the wire was admitted under; never longer than its own expiry.
    pub fn with_read_ceiling(mut self, ceiling: Duration) -> Self {
        self.read_ceiling = ceiling.min(airk_core::read_attempt::MAX_READ_BUDGET);
        self
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }
    pub fn request_id(&self) -> Option<airk_core::identity::Incarnation> {
        self.request_id
    }
    pub fn with_request_id(mut self, id: airk_core::identity::Incarnation) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.request_id.is_none_or(|prior| prior == id),
            "original read attempt identity cannot be rebound"
        );
        self.request_id = Some(id);
        Ok(self)
    }
    pub fn wire_attempt(&self) -> Option<airk_core::read_attempt::ReadAttemptBudget> {
        self.wire_attempt
    }
    pub fn with_wire_attempt(
        mut self,
        attempt: airk_core::read_attempt::ReadAttemptBudget,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.request_id
                .is_none_or(|prior| prior == attempt.request_id),
            "original read attempt identity cannot be rebound"
        );
        anyhow::ensure!(
            self.wire_attempt.is_none(),
            "original native read allowance already captured"
        );
        self.request_id = Some(attempt.request_id);
        self.wire_attempt = Some(attempt);
        self.wire_deadline = Some(self.deadline);
        Ok(self)
    }
    pub fn captured_transport_attempt(&self) -> Option<airk_core::read_attempt::ReadAttemptBudget> {
        (self.wire_deadline == Some(self.deadline))
            .then_some(self.wire_attempt)
            .flatten()
    }
    pub fn capture_transport_attempt(
        mut self,
        attempt: airk_core::read_attempt::ReadAttemptBudget,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.request_id == Some(attempt.request_id),
            "transport attempt identity mismatch"
        );
        if let Some(prior) = self.wire_attempt {
            anyhow::ensure!(
                attempt.clock == prior.clock
                    && attempt.schema == prior.schema
                    && attempt.expires_monotonic_ns <= prior.expires_monotonic_ns
                    && attempt.remaining_ns <= prior.remaining_ns,
                "transport attempt cannot enlarge original allowance"
            );
        }
        self.wire_attempt = Some(attempt);
        self.wire_deadline = Some(self.deadline);
        Ok(self)
    }
    pub fn cancellation(&self) -> &CancellationToken {
        &self.canceled
    }

    pub fn with_native_retry_deadline(mut self, deadline: Instant) -> Self {
        self.native_retry_deadline = Some(
            self.native_retry_deadline
                .map_or(deadline, |old| old.min(deadline))
                .min(self.deadline),
        );
        self
    }

    pub fn native_retry_deadline(&self) -> Option<Instant> {
        self.native_retry_deadline
    }

    pub fn with_lifetime_guard(mut self, guard: Arc<dyn std::any::Any + Send + Sync>) -> Self {
        self.lifetime_guards = Arc::new(LifetimeGuards(std::sync::Mutex::new(vec![guard])));
        self
    }

    pub fn lifetime_guard(&self) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
        let guards = self
            .lifetime_guards
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        (!guards.is_empty())
            .then(|| self.lifetime_guards.clone() as Arc<dyn std::any::Any + Send + Sync>)
    }

    /// Retain permit-only owners in the shared container visible to delivery
    /// and native tasks. A guard must never own this container or its context.
    pub fn retain_lifetime_guard(
        &self,
        guard: Arc<dyn std::any::Any + Send + Sync>,
    ) -> anyhow::Result<()> {
        let mut guards = self
            .lifetime_guards
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        anyhow::ensure!(guards.len() < 4, "read lifetime guard bound exceeded");
        guards.push(guard);
        Ok(())
    }

    pub fn retain_delivery_guard(&self, guard: Arc<dyn ReadDeliveryGuard>) -> anyhow::Result<()> {
        let mut held = self
            .delivery_custody
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("native delivery custody unavailable"))?;
        if let Some(prior) = held.as_ref() {
            anyhow::ensure!(
                prior.bindings_digest() == guard.bindings_digest(),
                "native delivery binding changed"
            );
        } else {
            *held = Some(guard);
        }
        Ok(())
    }
    pub fn with_delivery_guard_factory(mut self, factory: ReadDeliveryGuardFactory) -> Self {
        self.delivery_factory = Some(factory);
        self
    }
    /// Retain the native owner's lifetime after the read completes, before
    /// rendering and buffering for the transport's original write.
    pub fn retain_delivery(&self) -> anyhow::Result<()> {
        if let Some(factory) = &self.delivery_factory {
            self.retain_delivery_guard(factory(self)?)?;
        }
        Ok(())
    }

    /// Copy the opaque owner out before entering policy/native locks. Pending
    /// releases every policy lock; later polls repeat the same original fence.
    pub fn poll_delivery(
        &self,
        effect: &mut dyn FnMut() -> std::task::Poll<std::io::Result<usize>>,
    ) -> std::task::Poll<std::io::Result<usize>> {
        if self.canceled.is_cancelled() || Instant::now() >= self.deadline {
            return std::task::Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "original native delivery deadline or cancellation",
            )));
        }
        let guard = match self.delivery_custody.0.lock() {
            Ok(held) => held.clone(),
            Err(_) => {
                return std::task::Poll::Ready(Err(std::io::Error::other(
                    "native delivery custody unavailable",
                )));
            }
        };
        match guard {
            Some(guard) => guard.poll(effect),
            None => effect(),
        }
    }
    pub fn check_delivery_live(&self) -> std::io::Result<()> {
        if self.canceled.is_cancelled() || Instant::now() >= self.deadline {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "original native delivery deadline or cancellation",
            ));
        }
        let guard = self
            .delivery_custody
            .0
            .lock()
            .map_err(|_| std::io::Error::other("native delivery custody unavailable"))?
            .clone();
        if let Some(guard) = guard {
            guard.check_live()?;
        }
        Ok(())
    }
    pub fn retain_source_delivery_guard(
        &self,
        guard: Arc<dyn ReadSourceDeliveryGuard>,
    ) -> anyhow::Result<()> {
        let mut guards = self
            .source_custody
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("native source custody unavailable"))?;
        if let Some(prior) = guards.iter().find(|prior| prior.kind() == guard.kind()) {
            anyhow::ensure!(
                prior.identity() == guard.identity(),
                "native source custody changed"
            );
        } else {
            anyhow::ensure!(guards.len() < 2, "native source custody bound");
            guards.push(guard);
        }
        Ok(())
    }
    pub fn has_source_delivery(&self) -> bool {
        self.source_custody
            .0
            .lock()
            .map_or(true, |guards| !guards.is_empty())
    }
    pub fn poll_source_delivery(
        &self,
        effect: &mut dyn FnMut() -> std::task::Poll<std::io::Result<usize>>,
    ) -> std::task::Poll<std::io::Result<usize>> {
        let guards = match self.source_custody.0.lock() {
            Ok(guards) => guards.clone(),
            Err(_) => {
                return std::task::Poll::Ready(Err(std::io::Error::other(
                    "native source custody unavailable",
                )));
            }
        };
        let epoch = guards
            .iter()
            .find(|guard| guard.kind() == ReadSourceGuardKind::Epoch);
        let selected = guards
            .iter()
            .find(|guard| guard.kind() == ReadSourceGuardKind::Selection);
        if let Some(selected) = selected {
            // The extra epoch is fixed before work, never refreshed. The final
            // selected guard holds its own fixed issue+nonce through the poll;
            // a generation transition invalidates both, avoiding nested gates.
            if let Some(epoch) = epoch
                && let Err(error) = epoch.check()
            {
                return std::task::Poll::Ready(Err(error));
            }
            selected.poll(effect)
        } else if let Some(epoch) = epoch {
            epoch.poll(effect)
        } else {
            effect()
        }
    }

    pub fn with_worker_reap_observer(mut self, observer: WorkerReapObserver) -> Self {
        self.worker_reap_observer = Some(observer);
        self
    }

    pub fn native_completion_unsettled(&self) -> bool {
        self.native_unsettled.load(Ordering::Acquire)
    }

    pub fn with_worker_settlement_requester(
        mut self,
        requester: WorkerSettlementRequester,
    ) -> Self {
        self.worker_settlement_requester = Some(requester);
        self
    }

    /// Unknown outcomes retain bounded accepted capacity until the supervisor
    /// confirms this exact worker's reap. Cancellation cannot return credits.
    pub async fn wait_for_worker_reap(&self, identity: airk_core::service::WorkerIdentity) -> bool {
        self.native_unsettled.store(true, Ordering::Release);
        let mut requested = false;
        loop {
            if let Some(observer) = &self.worker_reap_observer {
                if observer(identity).unwrap_or(false) {
                    self.native_unsettled.store(false, Ordering::Release);
                    return true;
                }
            } else if self.lifetime_guard().is_none() {
                // Legacy one-shot callers transfer no HTTP capacity. Their
                // native supervisor still owns charges; this is NOT settlement.
                return false;
            }
            if !requested && let Some(requester) = &self.worker_settlement_requester {
                // Queue admission is not completion. A full/closed queue keeps
                // capacity charged and may be retried without replaying work.
                requested = requester(identity).is_ok();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Member/verification budgets may narrow the original allowance, never
    /// replace it. All members retain the same single logical retry credit.
    pub fn narrowed(&self, deadline: Instant) -> Self {
        Self {
            deadline: self.deadline.min(deadline),
            ..self.clone()
        }
    }

    /// A native worker returns a private admission proof; the original frontend
    /// owns the shared aggregate credit and async wait, not each worker process.
    pub fn remote_admission(mut self) -> Self {
        self.remote_admission = true;
        self
    }

    pub fn selection_admission_refused(&self) -> bool {
        self.selection_refused.load(Ordering::Acquire)
            && !self.handler_started.load(Ordering::Acquire)
    }

    pub(crate) fn execution_child(&self) -> Self {
        Self {
            canceled: self.canceled.child_token(),
            selection_refused: Arc::new(AtomicBool::new(false)),
            handler_started: Arc::new(AtomicBool::new(false)),
            ..self.clone()
        }
    }

    pub(crate) fn mark_handler_started(&self) {
        self.handler_started.store(true, Ordering::Release);
    }
    pub(crate) fn mark_selection_refused(&self) {
        self.selection_refused.store(true, Ordering::Release);
    }
    pub(crate) fn uses_remote_admission(&self) -> bool {
        self.remote_admission
    }
    pub(crate) fn is_live(&self) -> bool {
        !self.canceled.is_cancelled() && Instant::now() < self.deadline
    }
    /// Whether the caller of this read still waits for it at a given time. It
    /// is not the context itself, which owns the lifetime guards of the read.
    fn waits(&self) -> impl Fn(Instant) -> bool + Send + Sync + 'static {
        let (canceled, deadline) = (self.canceled.clone(), self.deadline);
        move |at| !canceled.is_cancelled() && at < deadline
    }
    /// `kernel` for one read, whose short waits for a busy index end with it.
    pub(crate) fn waiting(
        context: Option<&Self>,
        kernel: &airk_kernel::Kernel,
    ) -> airk_kernel::Kernel {
        match context {
            Some(context) => kernel.clone().with_read_wait(context.waits()),
            None => kernel.clone(),
        }
    }
    pub(crate) fn require_live(&self) -> anyhow::Result<()> {
        if self.is_live() {
            Ok(())
        } else {
            Err(ReadAttemptClosed.into())
        }
    }

    fn reserve_at(&self, now: Instant) -> bool {
        !self.canceled.is_cancelled()
            && now
                .checked_add(SELECTION_WAIT)
                .is_some_and(|after| after < self.selection_deadline())
            && self
                .retry_spent
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }

    fn selection_deadline(&self) -> Instant {
        self.native_retry_deadline
            .map_or(self.deadline, |deadline| self.deadline.min(deadline))
    }

    /// Call only for the native executor's authenticated pre-handler selection
    /// refusal, never a public JSON hint or an uncertain transport error.
    pub async fn wait_for_selection_admission(&self) -> bool {
        if !self.reserve_at(Instant::now()) {
            return false;
        }
        tokio::select! {
            biased;
            _ = self.canceled.cancelled() => false,
            _ = tokio::time::sleep(SELECTION_WAIT) => {
                !self.canceled.is_cancelled() && Instant::now() < self.selection_deadline()
            }
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod lifetime_tests;

#[cfg(test)]
mod delivery_tests;

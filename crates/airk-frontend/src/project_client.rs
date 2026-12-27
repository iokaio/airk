// SPDX-License-Identifier: Apache-2.0
//! A query client obtains one grant, then communicates only with the project worker.
use crate::{
    control_client,
    local_ipc::{self, Stream},
    project_protocol::{self as protocol, Accepted, Query},
};
use airk_core::service::{ControlMethod, ControlResponse, PROTOCOL_VERSION, ProjectBinding};
use airk_supervisor::project_supervisor::{ConnectionSetupPending, ResidentDemand, ResidentRead};
use anyhow::{Context, Result, ensure};
use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

mod status_observation;
pub(crate) use status_observation::StatusOwner;
use status_observation::{RequestTicket, RetiredRequest};
mod read_lifetime;
#[derive(Debug)]
enum RetrySetup {
    Deadline,
    WorkerUnavailable,
}
impl std::fmt::Display for RetrySetup {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Deadline => "direct setup deadline exceeded before query submission",
            Self::WorkerUnavailable => "direct worker setup temporarily unavailable",
        })
    }
}
impl std::error::Error for RetrySetup {}

/// Obtains one in-process selection connection grant: the service's own
/// `Management::connect_selection` then `ScopedConnectionDelivery::
/// take_in_process` (selection authority §3.2 step 4). Called for the first
/// connect and for every reconnect, so each re-runs admission.
pub type SelectionConnector = Arc<dyn Fn(ResidentDemand) -> SelectionGrantFuture + Send + Sync>;
/// Receives only a closed diagnostic class and an optional numeric OS code.
pub type SetupFailureLog = Arc<dyn Fn(&str) + Send + Sync>;
pub type SelectionGrantFuture =
    std::pin::Pin<Box<dyn Future<Output = Result<airk_core::service::ConnectionGrant>> + Send>>;

/// A window's W4 grant as one index's read session sees it. It holds no
/// nonce, lease or service instance: the connector owns the authority and
/// the failure bodies echo only the selection and its identity (F4, N3).
pub struct SelectionSession {
    pub window_selection: airk_core::service::WindowScopeSelection,
    pub scope_identity: airk_core::identity::Sha256Digest,
    pub index_id: airk_core::index_catalog::IndexId,
    pub connect: SelectionConnector,
    pub log_setup_failure: SetupFailureLog,
}

impl SelectionSession {
    fn scope(&self) -> airk_mcp::remote::ScopedScope {
        airk_mcp::remote::ScopedScope::Selection {
            window_scope_selection: self.window_selection.clone(),
            scope_identity: self.scope_identity,
        }
    }
}

fn waiting_for_resident_memory(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<ConnectionSetupPending>(),
        Some(ConnectionSetupPending::ResidentMemoryBudget)
    )
}

/// The selection-path setup refusal (§3.2 step 5):
/// `requested_scope` names the window selection and its scope identity
/// only; the error's text is never included.
fn selection_setup_rejection(
    session: &SelectionSession,
    error: &anyhow::Error,
) -> serde_json::Value {
    (session.log_setup_failure)(&setup_log_code(error));
    let scope = session.scope();
    if let Some(ConnectionSetupPending::ResidentCap { resident_limit }) =
        error.downcast_ref().copied()
    {
        return airk_mcp::remote::scoped_scope_resident_cap_failure(
            &scope,
            "scoped_connection_unavailable",
            resident_limit,
        );
    }
    if let Some(rejection) = restart_exhausted_rejection(error, Some(&scope)) {
        return rejection;
    }
    use airk_core::catalog_management::{CATALOG_SAVE_READ_CODE, POLICY_APPLYING_READ_CODE};
    let code = if error.is::<airk_core::catalog_management::FolderSaveReadPending>() {
        POLICY_APPLYING_READ_CODE
    } else if error.is::<airk_catalog_control::catalog_admission::CatalogAdmissionPending>() {
        CATALOG_SAVE_READ_CODE
    } else if error.is::<airk_catalog_control::catalog_coordinator::CatalogRevisionChanged>() {
        airk_core::catalog_management::CatalogRevisionChanged::CODE
    } else if error.is::<airk_catalog_control::catalog_coordinator::CatalogClockPending>() {
        "catalog_clock_pending"
    } else if airk_store::service::registry::source_scope_retryable(error) {
        "registry_busy"
    } else if error.is::<airk_core::service_resources::FolderNotStarted>() {
        airk_core::service_resources::PROJECT_RESTART_BACKOFF
    } else if error.is::<airk_core::service_resources::FolderStartsUsedUp>() {
        return exhausted_rejection(Some(&scope));
    } else {
        "scoped_connection_unavailable"
    };
    airk_mcp::remote::scoped_scope_setup_failure(&scope, code, setup_retryable(error), None)
}

/// Never format the error or its context: either may contain endpoint or grant data.
fn setup_log_code(error: &anyhow::Error) -> String {
    use std::io::ErrorKind;

    let io = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>());
    let class = if let Some(code) = airk_store::diagnostics::failure_code(error)
        && code.starts_with("sqlite_error_")
    {
        return format!("scoped_connect_{code}_os_none");
    } else if error.is::<airk_store::service::registry::SavedScopeExpired>() {
        "registry_observation_expired"
    } else if let Some(pending) =
        error.downcast_ref::<airk_supervisor::project_supervisor::ConnectionSetupPending>()
    {
        pending.code()
    } else if error.is::<airk_core::catalog_management::FolderSaveReadPending>() {
        airk_core::catalog_management::POLICY_APPLYING_READ_CODE
    } else if error.is::<airk_catalog_control::catalog_coordinator::CatalogRevisionChanged>() {
        "catalog_revision_changed"
    } else if error.is::<airk_catalog_control::catalog_coordinator::CatalogClockPending>() {
        "catalog_clock_pending"
    } else if error.is::<airk_catalog_control::catalog_admission::CatalogAdmissionPending>() {
        "catalog_admission_pending"
    } else if error.is::<airk_core::scoped_reads::ScopeReadRefused>() {
        "scope_refused"
    } else if let Some(setup) = error.downcast_ref::<RetrySetup>() {
        match setup {
            RetrySetup::Deadline => "setup_deadline",
            RetrySetup::WorkerUnavailable => "worker_unavailable",
        }
    } else if let Some(io) = io {
        match io.kind() {
            ErrorKind::NotFound => "io_not_found",
            ErrorKind::PermissionDenied => "io_permission_denied",
            ErrorKind::BrokenPipe => "io_broken_pipe",
            ErrorKind::ConnectionRefused => "io_connection_refused",
            ErrorKind::ConnectionReset => "io_connection_reset",
            ErrorKind::TimedOut => "io_timed_out",
            ErrorKind::UnexpectedEof => "io_unexpected_eof",
            _ => "io_other",
        }
    } else {
        "other"
    };
    let os = match io.and_then(std::io::Error::raw_os_error) {
        Some(code) if code < 0 => format!("neg{}", code.unsigned_abs()),
        Some(code) => code.to_string(),
        None => "none".to_string(),
    };
    format!("scoped_connect_{class}_os_{os}")
}

fn setup_retryable(error: &anyhow::Error) -> bool {
    use airk_supervisor::project_supervisor::{ConnectionSetupPending, WorkerStartFailed};

    if error.is::<WorkerStartFailed>()
        || matches!(
            error.downcast_ref::<ConnectionSetupPending>(),
            Some(ConnectionSetupPending::RestartExhausted)
        )
    {
        return false;
    }
    error.is::<RetrySetup>()
        || error.is::<airk_core::catalog_management::FolderSaveReadPending>()
        || airk_store::service::registry::source_scope_retryable(error)
        // The in-process selection and open admissions return these typed
        // pre-query transients (change-log entry 67); a refusal stays final.
        // A restart backoff exists only after this project's last start
        // failed (change-log entry 68 part 5). The read that met that failure
        // was refused as final; a read during the backoff reports the same
        // failed start, so the answer does not depend on which read came first.
        || error
            .downcast_ref::<ConnectionSetupPending>()
            .is_some_and(|pending| !matches!(pending, ConnectionSetupPending::RestartBackoff))
        || error.is::<airk_catalog_control::catalog_coordinator::CatalogRevisionChanged>()
        || error.is::<airk_catalog_control::catalog_coordinator::CatalogClockPending>()
        || error.is::<airk_catalog_control::catalog_admission::CatalogAdmissionPending>()
        || error.chain().any(|cause| {
            cause.downcast_ref::<std::io::Error>().is_some_and(|error| {
                matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound
                        | std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::UnexpectedEof
                )
            })
        })
}
async fn retry_setup<T, F, Fut>(
    mut connect: F,
    budget: Duration,
    attempts: usize,
    backoff: std::ops::RangeInclusive<Duration>,
    retryable: impl Fn(&anyhow::Error) -> bool,
) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let mut last_retryable = None;
    tokio::time::timeout(budget, async {
        for attempt in 0..attempts {
            match connect().await {
                Ok(connection) => return Ok(connection),
                Err(error) if attempt + 1 < attempts && retryable(&error) => {
                    last_retryable = Some(error);
                    tokio::time::sleep(
                        backoff
                            .start()
                            .saturating_mul(1u32 << attempt.min(6))
                            .min(*backoff.end()),
                    )
                    .await;
                }
                Err(error) => return Err(error),
            }
        }
        anyhow::bail!("direct setup attempt budget exhausted")
    })
    .await
    .unwrap_or_else(|_| {
        Err(match last_retryable {
            Some(cause) => cause.context(RetrySetup::Deadline),
            None => RetrySetup::Deadline.into(),
        })
    })
}

/// Setup has not submitted a query. It is safe to drop its future and return
/// the channel when the read ends, including while waiting for a channel.
async fn during_read_setup<T>(
    context: &airk_mcp::read_attempt::ReadAttemptContext,
    setup: impl Future<Output = T>,
) -> Option<T> {
    if Instant::now() >= context.deadline() {
        return None;
    }
    tokio::select! {
        biased;
        _ = context.cancellation().cancelled() => None,
        _ = tokio::time::sleep_until(context.deadline().into()) => None,
        result = setup => Some(result),
    }
}

fn restart_exhausted_rejection(
    error: &anyhow::Error,
    scope: Option<&airk_mcp::remote::ScopedScope>,
) -> Option<serde_json::Value> {
    matches!(
        error.downcast_ref()?,
        ConnectionSetupPending::RestartExhausted
    )
    .then(|| exhausted_rejection(scope))
}

fn exhausted_rejection(scope: Option<&airk_mcp::remote::ScopedScope>) -> serde_json::Value {
    use airk_core::service_resources::{WORKER_START_EXHAUSTED, WORKER_START_EXHAUSTED_MESSAGE};
    airk_mcp::remote::setup_failure_with_message(
        scope,
        WORKER_START_EXHAUSTED,
        WORKER_START_EXHAUSTED_MESSAGE,
    )
}

fn setup_rejection(error: &anyhow::Error) -> Option<serde_json::Value> {
    if let Some(rejection) = restart_exhausted_rejection(error, None) {
        return Some(rejection);
    }
    if error.is::<airk_core::scoped_reads::ScopeReadRefused>() {
        return serde_json::to_value(airk_mcp::response::error_result(error)).ok();
    }
    if !setup_retryable(error) {
        return None;
    }
    use airk_core::catalog_management::{self, CatalogRevisionChanged};
    let code = if error.is::<airk_catalog_control::catalog_coordinator::CatalogRevisionChanged>() {
        CatalogRevisionChanged::CODE
    } else if error.is::<airk_catalog_control::catalog_admission::CatalogAdmissionPending>() {
        catalog_management::CATALOG_SAVE_READ_CODE
    } else {
        "direct_query_setup"
    };
    let mut detail = serde_json::json!({"error":{"code":code,"reason":"busy",
        "query_submitted":false,"retryable":true,"retry_after_ms":100,
        "fresh_brokerage_required":true}});
    if let Some(message) = catalog_management::catalog_read_retry_message(code) {
        detail["error"]["message"] = message.into();
    }
    Some(serde_json::json!({"content":[{"type":"text","text":detail.to_string()}],"isError":true}))
}

pub struct Connection {
    member_channel: airk_host::read_attempt::member::RedeemedChannel,
    stream: Option<Stream>,
    identity: airk_core::service::WorkerIdentity,
    authorized_until: Instant,
    last_finished: Instant,
    healthy: bool,
    read_scope: Option<airk_core::service::ScopedReadRef>,
    read_attempt_supported: bool,
    status_receipt: airk_mcp::response::StatusReceipt,
}
impl Connection {
    pub async fn connect(root: &Path, project: ProjectBinding) -> Result<Self> {
        Self::connect_as(root, project, airk_core::usage::ClientFamily::Unknown).await
    }
    pub async fn connect_as(
        root: &Path,
        project: ProjectBinding,
        client: airk_core::usage::ClientFamily,
    ) -> Result<Self> {
        // No evidence query has been submitted. Every retry gets fresh health,
        // scope and a new short-lived grant; an uncertain query is never replayed.
        retry_setup(
            || Self::connect_once(root, project, client),
            Duration::from_secs(30),
            8,
            Duration::from_millis(100)..=Duration::from_secs(5),
            setup_retryable,
        )
        .await
    }
    async fn connect_frontend(
        root: &Path,
        project: ProjectBinding,
        client: airk_core::usage::ClientFamily,
        owner: &StatusOwner,
        ticket: RequestTicket,
    ) -> Result<Self> {
        retry_setup(
            || Self::connect_once_checked(root, project, client, Some((owner, &ticket))),
            Duration::from_secs(30),
            8,
            Duration::from_millis(100)..=Duration::from_secs(5),
            setup_retryable,
        )
        .await
    }
    async fn connect_once(
        root: &Path,
        project: ProjectBinding,
        client: airk_core::usage::ClientFamily,
    ) -> Result<Self> {
        Self::connect_once_checked(root, project, client, None).await
    }
    async fn connect_once_checked(
        root: &Path,
        project: ProjectBinding,
        client: airk_core::usage::ClientFamily,
        owner: Option<(&StatusOwner, &RequestTicket)>,
    ) -> Result<Self> {
        let response = {
            let _health_request = owner
                .map(|(owner, ticket)| {
                    owner
                        .after_evidence_wait(*ticket)
                        .and_then(|fresh| owner.admit_ticket(&fresh))
                })
                .transpose()?;
            control_client::request(root, ControlMethod::Health).await?
        };
        let observation = match response {
            ControlResponse::Health { observation } => observation,
            // A misplaced positive credential is a protocol error, never an
            // error payload to retain in a journal or export.
            ControlResponse::Connection { .. } => anyhow::bail!("service health protocol mismatch"),
            _ => anyhow::bail!("service health unavailable"),
        };
        ensure!(
            observation.version == env!("CARGO_PKG_VERSION"),
            "native service version differs from this client"
        );
        let _broker_request = owner
            .map(|(owner, ticket)| {
                owner
                    .after_evidence_wait(*ticket)
                    .and_then(|fresh| owner.admit_ticket(&fresh))
            })
            .transpose()?; // one request after health
        let response = control_client::request(root, ControlMethod::Connect { project }).await?;
        let (role, grant) = match response {
            ControlResponse::Connection { role, grant } => (role, grant),
            ControlResponse::Retry(retry)
                if retry.code == airk_core::catalog_management::CATALOG_SAVE_READ_CODE =>
            {
                return Err(
                    airk_catalog_control::catalog_admission::CatalogAdmissionPending.into(),
                );
            }
            ControlResponse::Failure { code }
            | ControlResponse::Retry(airk_core::service::ManagementRetry { code, .. })
                if code == airk_core::catalog_management::CatalogRevisionChanged::CODE =>
            {
                return Err(
                    airk_catalog_control::catalog_coordinator::CatalogRevisionChanged.into(),
                );
            }
            ControlResponse::Failure { code } if code == "scoped_read_unavailable" => {
                return Err(airk_core::scoped_reads::ScopeReadRefused.into());
            }
            ControlResponse::Failure { code }
                if code == ConnectionSetupPending::RestartExhausted.code() =>
            {
                return Err(ConnectionSetupPending::RestartExhausted.into());
            }
            ControlResponse::Failure { code } if code == "project_unregistered" => {
                anyhow::bail!(
                    "project is unregistered; review native registration before connecting"
                )
            }
            ControlResponse::Failure { code }
                if matches!(
                    code.as_str(),
                    "broker_busy"
                        | "project_starting_or_unavailable"
                        | "project_unavailable_or_busy"
                        | "previous_workers_draining"
                        | "catalog_clock_pending"
                        | "catalog_connection_busy"
                        | "catalog_admission_pending"
                        | "project_capacity_busy"
                        | "project_restart_backoff"
                ) =>
            {
                return Err(RetrySetup::WorkerUnavailable.into());
            }
            _ => anyhow::bail!("project unavailable; no direct-store fallback"),
        };
        ensure!(
            grant.protocol == PROTOCOL_VERSION
                && grant.identity.service == observation.instance
                && grant.identity.project == project
                && grant.caller == local_ipc::caller_identity()?
                && role == protocol::role(grant.identity.worker),
            "brokered worker identity mismatch"
        );
        Self::attach(
            root,
            &role,
            grant,
            client,
            airk_host::read_attempt::supported(&observation.version),
        )
        .await
    }
    /// Connect under a window's W4 grant: the grant comes from the service's
    /// in-process admission, never from a control-pipe brokerage (§3.2
    /// step 4), and must name the session's index and selection identity.
    async fn connect_selection(
        root: &Path,
        project: ProjectBinding,
        client: airk_core::usage::ClientFamily,
        owner: &StatusOwner,
        ticket: RequestTicket,
        session: &SelectionSession,
        single_index_status: bool,
    ) -> Result<Self> {
        // The same bounded pre-query retry as the brokered path. A worker that
        // stopped while idle reports `previous_workers_draining` until it exits;
        // each attempt takes a fresh in-process grant and submits no query.
        let budget = Duration::from_secs(30);
        let read = ResidentRead::new(budget);
        // The enclosing status call has three seconds for setup and its query.
        // Recheck resident availability without spending most of that in sleeps.
        let backoff_ceiling = if single_index_status {
            Duration::from_millis(300)
        } else {
            Duration::from_secs(5)
        };
        retry_setup(
            || {
                Self::connect_selection_once(
                    root,
                    project,
                    client,
                    owner,
                    ticket,
                    session,
                    read.demand(),
                )
            },
            budget,
            8,
            Duration::from_millis(100)..=backoff_ceiling,
            |error| {
                !(single_index_status && waiting_for_resident_memory(error))
                    && !error.is::<airk_core::catalog_management::FolderSaveReadPending>()
                    && !error
                        .is::<airk_catalog_control::catalog_admission::CatalogAdmissionPending>()
                    && !error
                        .is::<airk_catalog_control::catalog_coordinator::CatalogRevisionChanged>()
                    && setup_retryable(error)
            },
        )
        .await
    }
    async fn connect_selection_once(
        root: &Path,
        project: ProjectBinding,
        client: airk_core::usage::ClientFamily,
        owner: &StatusOwner,
        ticket: RequestTicket,
        session: &SelectionSession,
        demand: ResidentDemand,
    ) -> Result<Self> {
        let _admitted = owner
            .after_evidence_wait(ticket)
            .and_then(|fresh| owner.admit_ticket(&fresh))?;
        let grant = (session.connect)(demand).await?;
        let scope = grant
            .scope
            .context("selection connection omitted its native authority")?;
        scope.validate()?;
        ensure!(
            scope.index_id == session.index_id
                && scope.selection.scope_identity == session.scope_identity
                && scope.selection.catalog_revision
                    == session.window_selection.expected_catalog_revision,
            "selection connection differs from the window's grant"
        );
        ensure!(
            grant.protocol == PROTOCOL_VERSION
                && grant.identity.project == project
                && grant.caller == local_ipc::caller_identity()?,
            "brokered worker identity mismatch"
        );
        let role = protocol::role(grant.identity.worker);
        Self::attach(
            root,
            &role,
            grant,
            client,
            airk_host::read_attempt::supported(env!("CARGO_PKG_VERSION")),
        )
        .await
    }
    /// Hand an admitted grant to its worker over the private host-worker
    /// endpoint (the only serialized carrier of a selection scope, N3).
    async fn attach(
        root: &Path,
        role: &str,
        mut grant: airk_core::service::ConnectionGrant,
        client: airk_core::usage::ClientFamily,
        read_attempt_supported: bool,
    ) -> Result<Self> {
        let setup_started = Instant::now();
        let mut stream = tokio::time::timeout(
            Duration::from_secs(5),
            local_ipc::connect(&local_ipc::endpoint(root, role)?),
        )
        .await??;
        grant.client = client;
        local_ipc::write_message(&mut stream, &grant, Duration::from_secs(5)).await?;
        let accepted: Accepted = local_ipc::read_message(&mut stream, Duration::from_secs(5))
            .await?
            .ok_or_else(|| anyhow::anyhow!("project rejected connection grant"))?;
        ensure!(
            accepted.identity == grant.identity,
            "direct worker identity mismatch"
        );
        Ok(Self {
            stream: Some(stream),
            identity: grant.identity,
            member_channel: airk_host::read_attempt::member::RedeemedChannel::from_token(
                grant.token,
            ),
            authorized_until: setup_started + Duration::from_secs(55),
            last_finished: Instant::now(),
            healthy: true,
            read_scope: grant.scope,
            read_attempt_supported,
            status_receipt: Default::default(),
        })
    }
    pub(crate) fn reusable(&self, now: Instant) -> bool {
        self.healthy
            && now < self.authorized_until
            && now.saturating_duration_since(self.last_finished) < Duration::from_secs(25)
    }
    pub fn require_scope_fingerprint(
        &self,
        expected: airk_core::identity::Sha256Digest,
    ) -> Result<()> {
        if self
            .read_scope
            .is_some_and(|scope| scope.fingerprint == expected)
        {
            Ok(())
        } else {
            Err(airk_core::scoped_reads::ScopeReadRefused.into())
        }
    }

    fn reusable_for_source(&self, fence: SourceFence, now: Instant) -> bool {
        self.reusable(now)
            && self.identity.project == fence.project
            && self.identity.fencing_generation >= fence.fencing_generation
    }

    pub async fn call(
        &mut self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
    ) -> Result<serde_json::Value> {
        let context =
            airk_mcp::read_attempt::ReadAttemptContext::for_tool(&tool, Default::default());
        self.call_with_read_context(tool, arguments, context).await
    }
    pub async fn call_with_read_context(
        &mut self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> Result<serde_json::Value> {
        self.exchange(
            Query {
                frontend: None,
                tool,
                arguments,
                native: None,
                status_receipt: self.status_receipt,
                read_attempt: None,
            },
            context,
        )
        .await
    }
    pub async fn read_native(
        &mut self,
        request: airk_mcp::local::NativeRead,
    ) -> Result<serde_json::Value> {
        self.read_native_with_context(
            request,
            airk_mcp::read_attempt::ReadAttemptContext::new(
                Instant::now() + Duration::from_secs(125),
                Default::default(),
            ),
        )
        .await
    }
    pub async fn read_native_with_context(
        &mut self,
        request: airk_mcp::local::NativeRead,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> Result<serde_json::Value> {
        let context = if matches!(
            &request,
            airk_mcp::local::NativeRead::LocationTree(_)
                | airk_mcp::local::NativeRead::EvidenceRead(_)
                | airk_mcp::local::NativeRead::SourceProjection { .. }
                | airk_mcp::local::NativeRead::VerifyProjection { .. }
        ) {
            context
        } else {
            context.with_native_retry_deadline(Instant::now() + Duration::from_secs(5))
        };
        self.exchange(
            Query {
                frontend: None,
                tool: String::new(),
                arguments: Default::default(),
                native: Some(request),
                status_receipt: self.status_receipt,
                read_attempt: None,
            },
            context,
        )
        .await
    }
    async fn exchange(
        &mut self,
        mut query: Query,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> Result<serde_json::Value> {
        // Freshness authorizes this submission; it does not replace the
        // already bounded original read parent after native acceptance.
        let context = self.admitted_read_context(context, Instant::now())?;
        if self.read_attempt_supported {
            query.read_attempt = Some(airk_host::read_attempt::encode(
                &context,
                match context.request_id() {
                    Some(id) => id,
                    None => airk_kernel::service_broker::new_instance_id()?,
                },
            )?);
        }
        loop {
            ensure!(
                !context.cancellation().is_cancelled() && Instant::now() < context.deadline(),
                "native read deadline or cancellation before submission"
            );
            let member_offer = match (query.native.is_none(), query.read_attempt, self.read_scope) {
                (true, Some(wire), Some(scope)) => airk_host::read_attempt::member::offer(
                    &context,
                    wire,
                    self.member_channel,
                    self.identity,
                    scope,
                    &query.tool,
                )?,
                _ => None,
            };
            // A dropped async caller may leave an unread result on this stream. Mark
            // it unusable before the first write; restore only after a complete reply.
            self.healthy = false;
            let stream = self
                .stream
                .take()
                .context("native query stream unavailable")?;
            // Detaching a canceled outer future must not drop the native stream
            // or accepted capacity while the worker still owns this operation.
            let (result, stream) = read_lifetime::exchange(
                stream,
                query.clone(),
                self.identity,
                self.read_scope,
                context.clone(),
            )
            .await?;
            self.stream = stream;
            let result = result?;
            require_original_read_delivery(&context, Instant::now())?;
            self.last_finished = Instant::now();
            self.healthy = !result.rebind;
            self.status_receipt = result.status_receipt;
            if result.read_admission.is_some() && context.wait_for_selection_admission().await {
                // Only this exact proven pre-handler refusal can repeat. Keep
                // the original serialized deadline, request ID, scope and args.
                continue;
            }
            if result.read_admission.is_none()
                && let Some(offer) = member_offer
            {
                offer.deliver();
            }
            return Ok(result.result);
        }
    }

    fn admitted_read_context(
        &self,
        context: airk_mcp::read_attempt::ReadAttemptContext,
        now: Instant,
    ) -> Result<airk_mcp::read_attempt::ReadAttemptContext> {
        ensure!(
            self.reusable(now),
            "direct connection expired before query submission; obtain fresh brokerage"
        );
        Ok(context)
    }

    pub fn status_receipt(&self) -> airk_mcp::response::StatusReceipt {
        self.status_receipt
    }
    pub fn restore_status_receipt(&mut self, receipt: airk_mcp::response::StatusReceipt) {
        self.status_receipt = receipt;
    }
}

fn require_original_read_delivery(
    context: &airk_mcp::read_attempt::ReadAttemptContext,
    now: Instant,
) -> Result<()> {
    ensure!(
        !context.cancellation().is_cancelled() && now < context.deadline(),
        "native read completed after caller cancellation or deadline; delivery suppressed"
    );
    Ok(())
}

#[cfg(test)]
mod read_attempt_tests;

#[derive(Default)]
struct ClientState {
    connection: Option<Connection>,
    connection_scope: Option<CacheScope>,
    status_receipt: airk_mcp::response::StatusReceipt,
}

struct ChannelPool {
    capacity: Arc<airk_mcp::query_capacity::QueryCapacity>,
    slots: Vec<tokio::sync::Mutex<ClientState>>,
}
struct ChannelLease<'a> {
    state: Option<tokio::sync::MutexGuard<'a, ClientState>>,
    permit: Option<airk_mcp::query_capacity::QueryPermit>,
}
impl std::ops::Deref for ChannelLease<'_> {
    type Target = ClientState;
    fn deref(&self) -> &ClientState {
        self.state.as_deref().expect("leased channel")
    }
}
impl std::ops::DerefMut for ChannelLease<'_> {
    fn deref_mut(&mut self) -> &mut ClientState {
        self.state.as_deref_mut().expect("leased channel")
    }
}
impl Drop for ChannelLease<'_> {
    fn drop(&mut self) {
        // Return the actual channel before making its admission slot available.
        drop(self.state.take());
        drop(self.permit.take());
    }
}
impl Default for ChannelPool {
    fn default() -> Self {
        Self {
            capacity: airk_mcp::query_capacity::QueryCapacity::new(
                airk_core::service_resources::DEFAULT_QUERY_CONCURRENCY,
            ),
            slots: (0..airk_core::service_resources::MAX_QUERY_CONCURRENCY)
                .map(|_| tokio::sync::Mutex::new(ClientState::default()))
                .collect(),
        }
    }
}
impl ChannelPool {
    async fn acquire(&self, limit: usize) -> ChannelLease<'_> {
        self.capacity.configure(limit);
        for slot in self.slots.iter().skip(limit) {
            if let Ok(mut idle) = slot.try_lock() {
                *idle = ClientState::default();
            }
        }
        let permit = self
            .capacity
            .clone()
            .acquire_owned()
            .await
            .expect("pool lifetime follows status owner");
        // A queued caller may have observed a lower policy before another
        // caller increased capacity. Its permit uses the current shared limit;
        // search the complete fixed pool rather than that older prefix.
        for slot in &self.slots {
            if let Ok(state) = slot.try_lock() {
                return ChannelLease {
                    state: Some(state),
                    permit: Some(permit),
                };
            }
        }
        unreachable!("an admitted channel always has a free slot")
    }
    #[cfg(test)]
    async fn lock(&self) -> ChannelLease<'_> {
        self.acquire(airk_core::service_resources::DEFAULT_QUERY_CONCURRENCY)
            .await
    }
}

pub struct Backend {
    root: PathBuf,
    project: ProjectBinding,
    state: ChannelPool,
    state_waiters: Arc<tokio::sync::Semaphore>,
    latest_source: std::sync::Mutex<Option<SourceFence>>,
    status: Arc<StatusOwner>,
    client: std::sync::Mutex<airk_core::usage::ClientFamily>,
    /// A window's W4 grant (selection authority §3.2 step 4).
    selection_session: Option<SelectionSession>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceFence {
    pub namespace: airk_core::identity::Incarnation,
    pub revision: u64,
    pub project: ProjectBinding,
    pub fencing_generation: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CacheScope {
    Pinned(airk_core::identity::Incarnation),
    Registered(SourceFence),
    Source(SourceFence),
    Scoped {
        namespace: airk_core::identity::Incarnation,
        project: ProjectBinding,
        selection: airk_core::identity::Sha256Digest,
    },
}
impl From<airk_core::identity::Incarnation> for CacheScope {
    fn from(value: airk_core::identity::Incarnation) -> Self {
        Self::Pinned(value)
    }
}
pub(crate) fn source_scope_superseded() -> serde_json::Value {
    let detail = serde_json::json!({"error":{"code":"direct_query_setup","reason":"busy",
        "query_submitted":false,"retryable":true,"retry_after_ms":100,"fresh_brokerage_required":true}});
    serde_json::json!({"content":[{"type":"text","text":detail.to_string()}],"isError":true})
}
fn query_admission_busy() -> serde_json::Value {
    let detail = serde_json::json!({"error":{"code":"direct_query_admission","reason":"busy",
        "query_submitted":false,"retryable":true,"retry_after_ms":25,"fresh_brokerage_required":false}});
    serde_json::json!({"content":[{"type":"text","text":detail.to_string()}],"isError":true})
}
fn query_admission_closed() -> serde_json::Value {
    let detail = serde_json::json!({"error":{"code":"direct_query_admission","reason":"draining",
        "query_submitted":false,"retryable":false,"retry_after_ms":null,"fresh_brokerage_required":true}});
    serde_json::json!({"content":[{"type":"text","text":detail.to_string()}],"isError":true})
}
struct CachedStatus {
    scope: CacheScope,
    captured: Instant,
    observed_unix_ms: u64,
    body: serde_json::Value,
}
impl CachedStatus {
    #[cfg(test)]
    fn agrees_with(&self, result: &Result<serde_json::Value>) -> bool {
        let Ok(result) = result else {
            return false;
        };
        if result["isError"] == true {
            return false;
        }
        let Some(body) = result["content"][0]["text"]
            .as_str()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        else {
            return false;
        };
        [
            &body["publication"]["token"],
            &body["read"]["current_publication"]["token"],
            &body["read"]["publication"]["token"],
        ]
        .into_iter()
        .find(|token| token.is_string())
        .is_some_and(|token| *token == self.body["publication"]["token"])
    }
    fn new(scope: impl Into<CacheScope>, result: &serde_json::Value) -> Option<Self> {
        if result["isError"] == true {
            return None;
        }
        let body: serde_json::Value =
            serde_json::from_str(result["content"][0]["text"].as_str()?).ok()?;
        if body["index_state"] != "available" || !body["publication"]["token"].is_string() {
            return None;
        }
        Some(Self {
            scope: scope.into(),
            captured: Instant::now(),
            observed_unix_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis()
                .try_into()
                .ok()?,
            body,
        })
    }
    fn reply(
        &self,
        scope: impl Into<CacheScope>,
        now: Instant,
        cached: bool,
    ) -> Option<serde_json::Value> {
        let age = now.saturating_duration_since(self.captured);
        if scope.into() != self.scope || age >= Duration::from_secs(5) {
            return None;
        }
        let mut body = self.body.clone();
        body["observed_unix_ms"] = self.observed_unix_ms.into();
        body["cache_age_ms"] = (age.as_millis() as u64).into();
        body["cached"] = cached.into();
        Some(airk_mcp::unified::success(body))
    }
}

fn status_scope(
    root: &Path,
    project: ProjectBinding,
    deadline: Option<Instant>,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Option<CacheScope>> {
    if !root.join("service-1.4.sqlite3").try_exists()? {
        return Ok(None);
    }
    airk_store::service::registry::ServiceRegistry::with_saved_before(
        root,
        deadline,
        cancel,
        |registry| {
            let before = registry.source_scope_stamp(deadline)?;
            let registered = registry.get(project)?;
            let after = registry.source_scope_stamp(deadline)?;
            if before != after {
                return Err(airk_store::service::registry::SavedScopeExpired.into());
            }
            Ok(Some(CacheScope::Registered(SourceFence {
                namespace: after.namespace,
                revision: after.revision,
                project,
                fencing_generation: registered.fencing_generation,
            })))
        },
    )
}
/// Combined tool reads charge their execution share once their scoped worker
/// channel is ready. Native agent-code reads charge it inside the kernel
/// after acquiring the publication reader.
enum ChildOperation {
    Tool,
    Native(airk_core::native_reads::NativeRead),
}

impl airk_mcp::remote::RemoteTools for Backend {
    fn local_help(&self) -> bool {
        !self.scoped()
    }
    fn scoped_scope(&self) -> Option<airk_mcp::remote::ScopedScope> {
        self.selection_session.as_ref().map(SelectionSession::scope)
    }
    /// The uptime of `instance`, the incarnation the timed-out status
    /// request was itself dispatched on. Health is requested with that
    /// `expected_instance`, so another incarnation answers
    /// `service_instance_changed`; the reply must also name it. Any other
    /// reply, version or transport failure is not observed.
    fn service_startup(
        &self,
        instance: airk_core::identity::Incarnation,
    ) -> airk_mcp::remote::StartupFuture<'_> {
        Box::pin(async move {
            match control_client::request_for_instance(&self.root, ControlMethod::Health, instance)
                .await
            {
                Ok(ControlResponse::Health { observation })
                    if observation.version == env!("CARGO_PKG_VERSION")
                        && observation.instance == instance =>
                {
                    Some(airk_mcp::remote::ServiceStartup {
                        uptime_ms: observation.uptime_ms,
                    })
                }
                _ => None,
            }
        })
    }
    fn query_concurrency(&self) -> usize {
        airk_host::service_resource_policy::query_concurrency(&self.root)
    }
    fn close(&self) {
        self.state_waiters.close();
        self.status.close();
    }
    fn shutdown(&self) -> airk_mcp::remote::ReadyFuture<'_> {
        Box::pin(async move { self.status.shutdown().await })
    }
    fn client(&self, client: airk_core::usage::ClientFamily) {
        if let Ok(mut label) = self.client.lock() {
            *label = client;
        }
    }
    fn call(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.call_bound(tool, arguments, None, None, ChildOperation::Tool, None)
    }
    fn call_with_read_context(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
        _limit: usize,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.call_bound(
            tool,
            arguments,
            None,
            None,
            ChildOperation::Tool,
            Some(context),
        )
    }
}

impl Backend {
    /// Records, in the current status request's own dispatch record, the
    /// service of the connection that `airk_status` request is dispatched
    /// on. Other tools, and calls outside a status request, record nothing.
    fn record_status_connection(tool: &str, identity: airk_core::service::WorkerIdentity) {
        if tool == "airk_status" {
            airk_mcp::remote::StatusDispatch::record(identity.service);
        }
    }
    /// A catalog or selection session uses the restricted worker instead of
    /// performing an unrestricted pinned status read.
    fn scoped(&self) -> bool {
        self.selection_session.is_some()
    }
    fn accept_source_fence(&self, fence: SourceFence) -> bool {
        if fence.project != self.project {
            return false;
        }
        let mut latest = self
            .latest_source
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if latest.is_some_and(|old| {
            old.namespace != fence.namespace
                || old.revision > fence.revision
                || (old.revision == fence.revision
                    && old.fencing_generation > fence.fencing_generation)
        }) {
            return false;
        }
        *latest = Some(fence);
        true
    }
    fn source_fence_current(&self, scope: CacheScope) -> bool {
        match scope {
            CacheScope::Pinned(_) | CacheScope::Registered(_) | CacheScope::Scoped { .. } => true,
            CacheScope::Source(fence) => {
                self.latest_source
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .as_ref()
                    == Some(&fence)
            }
        }
    }
    #[cfg(test)]
    pub(crate) fn call_observed(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
        fence: SourceFence,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.call_bound(
            tool,
            arguments,
            Some(fence),
            None,
            ChildOperation::Tool,
            None,
        )
    }
    #[cfg(test)]
    pub(crate) fn call_observed_until(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
        fence: SourceFence,
        expires: Instant,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.call_bound(
            tool,
            arguments,
            Some(fence),
            Some(expires),
            ChildOperation::Tool,
            None,
        )
    }
    /// Typed native reads retain the caller's pool, budget and delivery tickets;
    /// no internal native operation becomes a callable MCP tool name.
    pub(crate) fn call_native_with_context(
        &self,
        request: airk_core::native_reads::NativeRead,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.call_bound(
            String::new(),
            Default::default(),
            None,
            None,
            ChildOperation::Native(request),
            Some(context),
        )
    }
    /// One page of the folder tree of this session's one folder. The worker
    /// answers with a `LocationTreeMemberReply`, or a setup refusal envelope.
    pub fn location_tree(
        &self,
        member: airk_core::location_tree::LocationTreeMember,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.call_native_with_context(
            airk_core::native_reads::NativeRead::LocationTree(Box::new(member)),
            context,
        )
    }
    /// One member of an evidence read in this session's one folder. The
    /// worker answers with an EvidenceMemberReply, or a setup refusal envelope.
    pub fn evidence_member(
        &self,
        member: airk_core::evidence_read::EvidenceMember,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.call_native_with_context(
            airk_core::native_reads::NativeRead::EvidenceRead(Box::new(member)),
            context,
        )
    }
    fn call_bound(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
        observed: Option<SourceFence>,
        source_expires: Option<Instant>,
        operation: ChildOperation,
        context: Option<airk_mcp::read_attempt::ReadAttemptContext>,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        let context = context.unwrap_or_else(|| {
            airk_mcp::read_attempt::ReadAttemptContext::for_tool(&tool, Default::default())
        });
        let context =
            source_expires.map_or_else(|| context.clone(), |expires| context.narrowed(expires));
        Box::pin(async move {
            if tool == "airk_status"
                && serde_json::from_value::<airk_mcp::StatusArgs>(serde_json::Value::Object(
                    arguments.clone(),
                ))
                .is_err()
            {
                return Ok(airk_mcp::unified::failure(
                    "INVALID_SCHEMA",
                    "Invalid status arguments.",
                ));
            }
            if let Some(fence) = observed
                && !self.accept_source_fence(fence)
            {
                return Ok(source_scope_superseded());
            }
            if source_expires.is_some_and(|until| Instant::now() >= until) {
                return Ok(source_scope_superseded());
            }
            if tool == "airk_status" && !self.scoped() {
                let client = self
                    .client
                    .lock()
                    .map(|value| *value)
                    .unwrap_or(airk_core::usage::ClientFamily::Unknown);
                return self
                    .status
                    .status_with_read_context(status_observation::StatusRequest {
                        root: self.root.clone(),
                        project: self.project,
                        args: arguments,
                        source: observed,
                        expires: source_expires,
                        client,
                        context,
                    })
                    .await;
            }
            if observed.is_none() && !self.scoped() {
                self.status
                    .bind_initial_pinned_scope(self.root.clone(), self.project, &context)
                    .await?;
            }
            // Capture logical receipt and actual-authority generation before any
            // evidence-channel wait. A later grant returns its own fresh ticket.
            let mut ticket = self.status.request_ticket(self.project, source_expires);
            if observed.is_some_and(|expected| ticket.scope != Some(CacheScope::Source(expected))) {
                return Ok(source_scope_superseded());
            }
            if self.status.accepting().is_err() {
                return Ok(query_admission_closed());
            }
            let setup_expired = || {
                use airk_core::evidence_read::EvidenceRefused::ReadAttemptExpired;
                if source_expires.is_some_and(|until| Instant::now() >= until) {
                    return source_scope_superseded();
                }
                match &self.selection_session {
                    Some(session) => airk_mcp::remote::scoped_scope_setup_failure(
                        &session.scope(),
                        ReadAttemptExpired.code(),
                        true,
                        None,
                    ),
                    None => airk_mcp::response::evidence_failure(&ReadAttemptExpired.error()),
                }
            };
            let waiting = match self.state_waiters.clone().try_acquire_owned() {
                Ok(waiting) => waiting,
                Err(tokio::sync::TryAcquireError::Closed) => return Ok(query_admission_closed()),
                Err(tokio::sync::TryAcquireError::NoPermits) => return Ok(query_admission_busy()),
            };
            let queue_expires = source_expires
                .unwrap_or_else(|| Instant::now() + Duration::from_secs(2))
                .min(Instant::now() + Duration::from_secs(2));
            let waited = tokio::select! {
                biased;
                _ = self.status.when_closed() => return Ok(query_admission_closed()),
                state = during_read_setup(&context, tokio::time::timeout_at(
                    tokio::time::Instant::from_std(queue_expires),
                    self.state.acquire(airk_host::service_resource_policy::query_concurrency(&self.root)),
                )) => state,
            };
            let mut state = match waited {
                None => return Ok(setup_expired()),
                Some(Ok(state)) => state,
                Some(Err(_)) => {
                    return Ok(
                        if source_expires.is_some_and(|until| Instant::now() >= until) {
                            source_scope_superseded()
                        } else {
                            query_admission_busy()
                        },
                    );
                }
            };
            drop(waiting);
            if Instant::now() >= queue_expires {
                return Ok(
                    if source_expires.is_some_and(|until| Instant::now() >= until) {
                        source_scope_superseded()
                    } else {
                        query_admission_busy()
                    },
                );
            }
            ticket = match self.status.after_evidence_wait(ticket) {
                Ok(ticket) => ticket,
                Err(_) => return Ok(source_scope_superseded()),
            };
            if source_expires.is_some_and(|until| Instant::now() >= until)
                || observed
                    .is_some_and(|fence| !self.source_fence_current(CacheScope::Source(fence)))
                || !self.status.ticket_current(&ticket)
            {
                return Ok(source_scope_superseded());
            }
            if state.connection.as_ref().is_none_or(|connection| {
                !self
                    .status
                    .transport_reusable(&ticket, state.connection_scope, connection)
            }) {
                state.connection = None;
                state.connection_scope = None;
                let client = self
                    .client
                    .lock()
                    .map(|value| *value)
                    .unwrap_or(airk_core::usage::ClientFamily::Unknown);
                let single_index_status =
                    tool == "airk_status" && matches!(operation, ChildOperation::Tool);
                let connect = async {
                    if let Some(session) = &self.selection_session {
                        Connection::connect_selection(
                            &self.root,
                            self.project,
                            client,
                            &self.status,
                            ticket,
                            session,
                            single_index_status,
                        )
                        .await
                    } else {
                        Connection::connect_frontend(
                            &self.root,
                            self.project,
                            client,
                            &self.status,
                            ticket,
                        )
                        .await
                    }
                };
                let Some(connected) = during_read_setup(&context, connect).await else {
                    return Ok(setup_expired());
                };
                if source_expires.is_some_and(|until| Instant::now() >= until)
                    || observed
                        .is_some_and(|fence| !self.source_fence_current(CacheScope::Source(fence)))
                    || !self.status.ticket_scope_current(&ticket)
                {
                    return Ok(source_scope_superseded());
                }
                let connection = match connected {
                    Ok(connection) => connection,
                    Err(error) if error.is::<RetiredRequest>() => {
                        return Ok(source_scope_superseded());
                    }
                    Err(error) => {
                        if let Some(session) = &self.selection_session {
                            if single_index_status
                                && matches!(
                                    error.downcast_ref(),
                                    Some(
                                        ConnectionSetupPending::ResidentMemoryBudget
                                            | ConnectionSetupPending::ResidentMemoryReclaim
                                    )
                                )
                            {
                                return Ok(airk_mcp::unified::success(serde_json::json!({
                                    "version": env!("CARGO_PKG_VERSION"),
                                    "health": "unknown",
                                    "index_state": "unknown",
                                    "publication": null,
                                    "files": null,
                                    "chunks": null,
                                    "requested_scope": {
                                        "confirmed": false,
                                        "selection": session.scope().requested(),
                                    },
                                    "index_error": {
                                        "code": airk_core::service_resources::WaitReason::MemoryBudget,
                                        "stage": "setup",
                                        "retryable": true,
                                        "message": airk_core::service_resources::MEMORY_BUDGET_WAIT_MESSAGE,
                                    },
                                })));
                            }
                            return Ok(selection_setup_rejection(session, &error));
                        }
                        return setup_rejection(&error).ok_or(error);
                    }
                };
                ticket = match self
                    .status
                    .authenticated_worker(ticket, connection.identity)
                {
                    Ok(ticket) => ticket,
                    Err(error) if error.is::<RetiredRequest>() => {
                        return Ok(source_scope_superseded());
                    }
                    Err(error) => return Err(error),
                };
                state.connection_scope = ticket.scope;
                state.connection = Some(connection);
            } else {
                ticket = match self.status.authenticated_worker(
                    ticket,
                    state
                        .connection
                        .as_ref()
                        .expect("checked evidence connection")
                        .identity,
                ) {
                    Ok(ticket) => ticket,
                    Err(error) if error.is::<RetiredRequest>() => {
                        return Ok(source_scope_superseded());
                    }
                    Err(error) => return Err(error),
                };
            }
            if let Some(connection) = state.connection.as_ref() {
                Self::record_status_connection(&tool, connection.identity);
            }
            if source_expires.is_some_and(|until| Instant::now() >= until)
                || observed
                    .is_some_and(|fence| !self.source_fence_current(CacheScope::Source(fence)))
                || !self.status.ticket_current(&ticket)
            {
                return Ok(source_scope_superseded());
            }
            let receipt = if ticket.scope.is_some() {
                ticket.receipt
            } else {
                state.status_receipt
            };
            let connection = state
                .connection
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("project connection unavailable"))?;
            connection.restore_status_receipt(receipt);
            let _query = match self.status.admit_ticket(&ticket) {
                Ok(permit) => permit,
                Err(_) => return Ok(source_scope_superseded()),
            };
            let result = match operation {
                ChildOperation::Native(request) => {
                    connection.read_native_with_context(request, context).await
                }
                ChildOperation::Tool => {
                    connection
                        .call_with_read_context(tool, arguments, context)
                        .await
                }
            };
            if result.is_ok() {
                let receipt = connection.status_receipt();
                state.status_receipt = receipt;
                if ticket.scope.is_some() {
                    self.status.adopt_receipt(
                        (ticket.scope, ticket.scalar_epoch, ticket.receipt),
                        receipt,
                    );
                }
            } else {
                state.connection = None;
                state.connection_scope = None;
            }
            // Logical invalidation does not retire authenticated transport authority.
            self.status.invalidate();
            result
        })
    }
}

pub fn tools(root: PathBuf, project: ProjectBinding) -> Arc<dyn airk_mcp::remote::RemoteTools> {
    source_tools(root, project)
}
pub(crate) fn source_tools(root: PathBuf, project: ProjectBinding) -> Arc<Backend> {
    Arc::new(Backend {
        root,
        project,
        state: ChannelPool::default(),
        state_waiters: Arc::new(tokio::sync::Semaphore::new(128)),
        latest_source: std::sync::Mutex::new(None),
        status: Arc::new(StatusOwner::default()),
        client: std::sync::Mutex::new(airk_core::usage::ClientFamily::Cli),
        selection_session: None,
    })
}

/// One index of a window's W4 grant read through its backing project's
/// worker. Every connect and reconnect calls `session.connect` (the
/// in-process admission), never the control-pipe brokerage (§3.2 step 4).
pub fn selection_tools(
    root: PathBuf,
    project: ProjectBinding,
    session: SelectionSession,
) -> Result<Arc<Backend>> {
    let status = Arc::new(StatusOwner::default());
    let semantic = (
        &session.window_selection,
        &session.scope_identity,
        &session.index_id,
    );
    status.scoped_scope(
        session.window_selection.namespace,
        project,
        airk_core::identity::framed_digest(
            b"airk/frontend-selection-session/1",
            &[&serde_json::to_vec(&semantic)?],
        ),
    );
    Ok(Arc::new(Backend {
        root,
        project,
        state: ChannelPool::default(),
        state_waiters: Arc::new(tokio::sync::Semaphore::new(128)),
        latest_source: Default::default(),
        status,
        client: std::sync::Mutex::new(airk_core::usage::ClientFamily::Cli),
        selection_session: Some(session),
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn status_cache_is_success_only_expires_at_five_seconds_and_fences_recreated_registries() {
        let scope = airk_core::identity::Incarnation::from_bytes([1; 16]);
        let value = airk_mcp::unified::success(
            serde_json::json!({"version":"1.6.1","health":"ok","index_state":"available","publication":{"token":"exact-original-token"}}),
        );
        let cached = super::CachedStatus::new(scope, &value).unwrap();
        assert!(cached.agrees_with(&Ok(value.clone())));
        assert!(!cached.agrees_with(&Ok(airk_mcp::unified::success(
            serde_json::json!({"publication":{"token":"new-rebuilt-token"}})
        ))));
        assert!(!cached.agrees_with(&Ok(airk_mcp::unified::failure(
            "current_revision_expired",
            "retired token"
        ))));

        let reply = cached
            .reply(
                scope,
                cached.captured + std::time::Duration::from_millis(4999),
                true,
            )
            .unwrap();
        assert_eq!(reply["structuredContent"]["cache_age_ms"], 4999);
        assert_eq!(reply["structuredContent"]["cached"], true);
        assert_eq!(
            reply["structuredContent"]["publication"]["token"],
            "exact-original-token"
        );
        assert!(
            cached
                .reply(
                    scope,
                    cached.captured + std::time::Duration::from_secs(5),
                    true
                )
                .is_none()
        );
        assert!(
            cached
                .reply(
                    airk_core::identity::Incarnation::from_bytes([2; 16]),
                    cached.captured,
                    true
                )
                .is_none()
        );
        for state in ["unknown", "unavailable"] {
            assert!(
                super::CachedStatus::new(
                    scope,
                    &airk_mcp::unified::success(serde_json::json!({"index_state":state}))
                )
                .is_none()
            );
        }
        assert!(
            super::CachedStatus::new(scope, &airk_mcp::unified::failure("failure", "unavailable"))
                .is_none()
        );
    }
    #[tokio::test]
    async fn status_without_a_registered_scope_never_creates_an_index() -> anyhow::Result<()> {
        let control = airk_host::test_support::tempdir()?;
        let project = "ab".repeat(32).parse()?;
        let backend = super::tools(control.path().into(), project);
        let error = backend
            .call("airk_status".into(), Default::default())
            .await
            .unwrap_err();
        assert_eq!(
            error.root_cause().to_string(),
            "registered status scope unavailable"
        );
        assert!(std::fs::read_dir(control.path())?.next().is_none());
        let invalid = backend
            .call(
                "airk_status".into(),
                serde_json::json!({"project":"foreign"})
                    .as_object()
                    .unwrap()
                    .clone(),
            )
            .await?;
        assert_eq!(invalid["isError"], true);
        Ok(())
    }
    use super::*;

    #[tokio::test]
    async fn setup_retries_transient_admission_without_replaying_a_submitted_query() -> Result<()> {
        let mut attempts = 0;
        let result = retry_setup(
            || {
                attempts += 1;
                std::future::ready(if attempts < 3 {
                    Err(RetrySetup::WorkerUnavailable.into())
                } else {
                    Ok(42)
                })
            },
            Duration::from_secs(1),
            4,
            Duration::from_millis(1)..=Duration::from_secs(5),
            setup_retryable,
        )
        .await?;
        assert_eq!(result, 42);
        assert_eq!(attempts, 3);
        let mut refused = 0;
        let result: Result<()> = retry_setup(
            || {
                refused += 1;
                std::future::ready(Err(anyhow::anyhow!("worker identity mismatch")))
            },
            Duration::from_secs(1),
            4,
            Duration::from_millis(1)..=Duration::from_secs(5),
            setup_retryable,
        )
        .await;
        assert!(result.is_err());
        assert_eq!(refused, 1);
        Ok(())
    }
    #[tokio::test]
    async fn setup_has_finite_attempts_and_an_independent_deadline() {
        let mut attempts = 0;
        let result: Result<()> = retry_setup(
            || {
                attempts += 1;
                std::future::ready(Err(RetrySetup::WorkerUnavailable.into()))
            },
            Duration::from_secs(1),
            3,
            Duration::from_millis(1)..=Duration::from_secs(5),
            setup_retryable,
        )
        .await;
        assert!(result.is_err());
        assert_eq!(attempts, 3);
        let result: Result<()> = retry_setup(
            std::future::pending,
            Duration::from_millis(10),
            3,
            Duration::from_millis(1)..=Duration::from_secs(5),
            setup_retryable,
        )
        .await;
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("before query submission")
        );
        assert!(!setup_retryable(
            &std::io::Error::from(std::io::ErrorKind::PermissionDenied).into()
        ));
        assert!(setup_retryable(
            &std::io::Error::from(std::io::ErrorKind::ConnectionReset).into()
        ));
    }

    /// Change-log entry 67: the typed transients of an in-process selection
    /// or open admission are retried before query submission and reported
    /// as retryable; a scope refusal and untyped text are not.
    #[test]
    fn typed_in_process_setup_transients_are_retryable() {
        use airk_catalog_control::catalog_coordinator::{
            CatalogClockPending, CatalogRevisionChanged,
        };
        use airk_supervisor::project_supervisor::ConnectionSetupPending;
        for error in [
            anyhow::Error::new(ConnectionSetupPending::Queue).context("selection admission"),
            anyhow::Error::new(ConnectionSetupPending::Draining),
            anyhow::Error::new(CatalogRevisionChanged).context("selection admission"),
            anyhow::Error::new(CatalogClockPending),
        ] {
            assert!(setup_retryable(&error), "{error:#}");
            let envelope = setup_rejection(&error).unwrap();
            let detail: serde_json::Value =
                serde_json::from_str(envelope["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(detail["error"]["retryable"], true);
        }
        for error in [
            anyhow::Error::new(airk_core::scoped_reads::ScopeReadRefused),
            anyhow::anyhow!("catalog_clock_pending"),
            anyhow::anyhow!("previous_workers_draining"),
        ] {
            assert!(!setup_retryable(&error), "{error:#}");
        }
    }

    /// Change-log entry 68 part 5: a restart backoff follows a failed start,
    /// whose own read was refused as final (`deleted_source_recovery`: the
    /// first read of a missing-storage member). A read during the backoff
    /// gets the same final answer, whichever read comes first.
    #[test]
    fn a_restart_backoff_after_a_failed_start_is_final_like_the_failed_start() {
        use airk_supervisor::project_supervisor::ConnectionSetupPending;
        let failed_start = anyhow::anyhow!("channel is empty and sending half is closed")
            .context("project startup failed or timed out");
        let backoff = anyhow::Error::new(ConnectionSetupPending::RestartBackoff)
            .context("selection admission");
        assert!(!setup_retryable(&failed_start));
        assert!(!setup_retryable(
            &anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::NotFound))
                .context(airk_supervisor::project_supervisor::WorkerStartFailed)
        ));
        assert!(!setup_retryable(&backoff));
        assert_eq!(setup_retryable(&failed_start), setup_retryable(&backoff));
        assert!(setup_rejection(&backoff).is_none());
        assert!(setup_retryable(
            &anyhow::Error::new(ConnectionSetupPending::ResidentCapacity)
                .context("selection admission")
        ));
    }

    #[test]
    fn only_temporary_pre_submission_setup_failures_get_a_retry_receipt() {
        let refusal = anyhow::Error::new(airk_core::scoped_reads::ScopeReadRefused);
        assert!(!setup_retryable(&refusal));
        let envelope = setup_rejection(&refusal).unwrap();
        let detail: serde_json::Value =
            serde_json::from_str(envelope["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(envelope["isError"], true);
        assert_eq!(detail["error"]["code"], "scoped_read_unavailable");
        assert_eq!(detail["error"]["retryable"], false);
        for error in [
            anyhow::Error::new(RetrySetup::WorkerUnavailable),
            std::io::Error::from(std::io::ErrorKind::ConnectionRefused).into(),
        ] {
            let envelope = setup_rejection(&error).unwrap();
            let detail: serde_json::Value =
                serde_json::from_str(envelope["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(envelope["isError"], true);
            assert_eq!(detail["error"]["code"], "direct_query_setup");
            assert_eq!(detail["error"]["query_submitted"], false);
            assert_eq!(detail["error"]["fresh_brokerage_required"], true);
            assert_eq!(detail["error"]["retryable"], true);
        }
        for error in [
            anyhow::anyhow!("identity mismatch"),
            anyhow::anyhow!("query outcome unknown"),
            std::io::Error::from(std::io::ErrorKind::PermissionDenied).into(),
        ] {
            assert!(setup_rejection(&error).is_none());
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn canceled_direct_exchange_is_not_reused_and_known_deadlines_precede_submission()
    -> Result<()> {
        let directory = airk_host::test_support::tempdir()?;
        let root = directory.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        let endpoint = local_ipc::endpoint(&root, "direct-client-lifetime-test")?;
        let mut listener = local_ipc::Listener::bind(&endpoint)?;
        let sent = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let peer_sent = sent.clone();
        let peer_release = release.clone();
        let peer = tokio::spawn(async move {
            let mut stream = listener.accept().await?;
            let query: Query = local_ipc::read_message(&mut stream, Duration::from_secs(5))
                .await?
                .ok_or_else(|| anyhow::anyhow!("test query not submitted"))?;
            ensure!(query.tool == "airk_status", "unexpected fixture request");
            peer_sent.notify_one();
            peer_release.notified().await;
            let _ = local_ipc::write_message(
                &mut stream,
                &serde_json::json!({"fixture":"complete"}),
                Duration::from_secs(5),
            )
            .await;
            Ok::<_, anyhow::Error>(())
        });
        let stream = local_ipc::connect(&endpoint).await?;
        let now = Instant::now();
        let mut connection = Connection {
            member_channel: airk_host::read_attempt::member::RedeemedChannel::from_token(
                airk_core::identity::Sha256Digest::from_bytes([18; 32]),
            ),
            stream: Some(stream),
            identity: airk_core::service::WorkerIdentity {
                service: airk_core::identity::Incarnation::from_bytes([1; 16]),
                worker: airk_core::identity::Incarnation::from_bytes([2; 16]),
                project: "ab".repeat(32).parse()?,
                fencing_generation: 1,
            },
            authorized_until: now + Duration::from_secs(55),
            last_finished: now,
            healthy: true,
            read_scope: None,
            read_attempt_supported: false,
            status_receipt: Default::default(),
        };
        assert!(connection.reusable(now + Duration::from_secs(24)));
        assert!(!connection.reusable(now + Duration::from_secs(25)));
        assert!(!connection.reusable(now + Duration::from_secs(56)));
        {
            let request = connection.call("airk_status".into(), Default::default());
            tokio::pin!(request);
            tokio::select! {
                _=sent.notified()=>{},
                result=&mut request=>anyhow::bail!("fixture exchange completed before cancellation: {result:?}"),
            }
        }
        assert!(!connection.reusable(Instant::now()));
        drop(connection);
        release.notify_one();
        peer.await??;
        Ok(())
    }
}

#[cfg(test)]
mod selection_session_tests {
    use super::*;
    use airk_mcp::remote::RemoteTools as _;
    use serde_json::json;

    /// 1.8.220 G3 rerun: a search met `previous_workers_draining` right after
    /// the project worker stopped while idle and failed at once. The selection
    /// path must take a fresh grant again, as the brokered path does.
    #[tokio::test]
    async fn selection_setup_retries_a_draining_worker_with_a_fresh_grant() -> Result<()> {
        use airk_supervisor::project_supervisor::ConnectionSetupPending;
        let root = airk_host::test_support::tempdir()?;
        let selection = serde_json::from_value(json!({
            "namespace": "0a".repeat(16), "expected_catalog_revision": 12,
            "index_ids": ["idx_01010101010101010101010101010101"],
            "project_ids": [],
        }))?;
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = calls.clone();
        let codes = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let logged = codes.clone();
        let backend = selection_tools(
            root.path().into(),
            "44".repeat(32).parse()?,
            SelectionSession {
                log_setup_failure: Arc::new(move |code| logged.lock().unwrap().push(code.into())),
                window_selection: selection,
                scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
                index_id: "idx_01010101010101010101010101010101".parse()?,
                connect: Arc::new(move |_| {
                    let attempt = counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Box::pin(async move {
                        if attempt == 0 {
                            Err(anyhow::Error::new(ConnectionSetupPending::Draining))
                        } else {
                            anyhow::bail!("fixture final refusal")
                        }
                    })
                }),
            },
        )?;
        let body = backend
            .call(
                "fixture_worker_query".into(),
                json!({"query":"pin"}).as_object().unwrap().clone(),
            )
            .await?;
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        // Only the final, non-transient refusal reaches the caller.
        assert_eq!(&*codes.lock().unwrap(), &["scoped_connect_other_os_none"]);
        assert_eq!(
            body["structuredContent"]["error"]["code"],
            "scoped_connection_unavailable"
        );
        assert_eq!(body["structuredContent"]["error"]["retryable"], false);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn scoped_status_reports_memory_wait_without_retrying_admission() -> Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = airk_host::test_support::tempdir()?;
        let selection = json!({
            "namespace": "0a".repeat(16), "expected_catalog_revision": 12,
            "index_ids": ["idx_01010101010101010101010101010101"], "project_ids": [],
        });
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let project = "44".repeat(32).parse::<ProjectBinding>()?;
        let backend = selection_tools(
            root.path().into(),
            project,
            SelectionSession {
                log_setup_failure: Arc::new(|_| {}),
                window_selection: serde_json::from_value(selection.clone())?,
                scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
                index_id: "idx_01010101010101010101010101010101".parse()?,
                connect: Arc::new(move |_| {
                    let attempt = counted.fetch_add(1, Ordering::SeqCst);
                    Box::pin(async move {
                        if attempt < 2 {
                            Err(ConnectionSetupPending::ResidentMemoryBudget.into())
                        } else {
                            anyhow::bail!("fixture final refusal")
                        }
                    })
                }),
            },
        )?;
        let started = tokio::time::Instant::now();
        let reply = airk_mcp::unified::observe_index_status(
            backend.clone(),
            project,
            airk_mcp::read_attempt::ReadAttemptContext::for_tool("airk_status", Default::default()),
        )
        .await?;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(tokio::time::Instant::now(), started);
        assert_eq!(reply["isError"], false);
        let body = &reply["structuredContent"];
        assert_eq!(body["health"], "unknown");
        assert_eq!(body["index_state"], "unknown");
        assert!(body.get("scope_observation").is_none());
        for field in ["publication", "files", "chunks"] {
            assert_eq!(body.get(field), Some(&serde_json::Value::Null));
        }
        assert_eq!(
            body["requested_scope"],
            json!({"confirmed": false, "selection": {
                "window_scope_selection": selection, "scope_identity": "5c".repeat(32),
            }})
        );
        assert_eq!(
            body["index_error"],
            json!({
                "code": "memory_budget", "stage": "setup", "retryable": true, "message": "Waiting for memory",
            })
        );

        let evidence = backend
            .call_native_with_context(
                airk_core::native_reads::NativeRead::Settings {
                    view: airk_core::native_reads::SettingsView::Roots,
                    cursor: None,
                    max_bytes: 20 << 10,
                },
                airk_mcp::read_attempt::ReadAttemptContext::for_tool("", Default::default()),
            )
            .await?;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "evidence still retries memory admission"
        );
        assert_eq!(evidence["isError"], true);
        assert_eq!(
            evidence["structuredContent"]["error"]["code"],
            "scoped_connection_unavailable"
        );
        Ok(())
    }

    #[tokio::test]
    async fn scoped_status_observes_readiness_after_a_queued_resident_is_admitted() -> Result<()> {
        use airk_core::{
            identity::{Incarnation, Sha256Digest},
            scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
            service::{ConnectionGrant, JobKind, ScopedReadRef, WorkerIdentity},
            service_resources::{ResourceConfiguration, WaitReason},
        };
        use airk_kernel::service_resources::Resources;
        use std::sync::Mutex;

        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        let identity = WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([2; 16]),
            project: Sha256Digest::from_bytes([3; 32]),
            fencing_generation: 1,
        };
        let config = ResourceConfiguration {
            memory_bytes: Some(2 << 30),
            ..Default::default()
        };
        let mut resources = Resources::new(config.clone(), 2, Some(8 << 30))?;
        resources.resident_started(WorkerIdentity {
            worker: Incarnation::from_bytes([4; 16]),
            project: Sha256Digest::from_bytes([5; 32]),
            ..identity
        })?;
        resources.pending(
            identity.project,
            identity.project,
            JobKind::Index,
            Instant::now(),
        )?;
        resources.reconfigure(ResourceConfiguration {
            memory_bytes: Some(1 << 30),
            ..config.clone()
        })?;
        let full = resources.snapshot();
        assert_eq!(full.memory_limit_bytes, 1 << 30);
        assert_eq!(
            (
                full.resident_workers,
                full.resident_limit,
                full.waiting_projects
            ),
            (1, 2, 1)
        );
        assert_eq!(
            resources.work_wait_reason(identity.project),
            Some(WaitReason::MemoryBudget)
        );
        let resources = Arc::new(Mutex::new(resources));
        let admission = Arc::clone(&resources);

        let scope = ScopedReadRef {
            schema: 1,
            lease_generation: 1,
            index_id: "idx_01010101010101010101010101010101".parse()?,
            selection: SelectionScopeRef {
                owner: SelectionOwnerKind::Admin,
                grant_nonce: Incarnation::from_bytes([6; 16]),
                service_instance: identity.service,
                scope_identity: Sha256Digest::from_bytes([7; 32]),
                catalog_revision: serde_json::from_value(json!(12))?,
            },
            fingerprint: Sha256Digest::from_bytes([8; 32]),
        };
        let grant = ConnectionGrant {
            protocol: PROTOCOL_VERSION,
            identity,
            caller: local_ipc::caller_identity()?,
            token: Sha256Digest::from_bytes([9; 32]),
            ttl_ms: 5000,
            client: airk_core::usage::ClientFamily::Unknown,
            scope: Some(scope),
        };
        let backend = selection_tools(
            root.clone(),
            identity.project,
            SelectionSession {
                log_setup_failure: Arc::new(|_| {}),
                window_selection: serde_json::from_value(json!({
                    "namespace": "0a".repeat(16), "expected_catalog_revision": 12,
                    "index_ids": [scope.index_id], "project_ids": [],
                }))?,
                scope_identity: scope.selection.scope_identity,
                index_id: scope.index_id,
                connect: Arc::new(move |_| {
                    let grant = grant.clone();
                    let admission = Arc::clone(&admission);
                    Box::pin(async move {
                        let mut resources = admission.lock().unwrap();
                        if resources.resident_wait_reason() == Some(WaitReason::MemoryBudget) {
                            return Err(ConnectionSetupPending::ResidentMemoryBudget.into());
                        }
                        resources.resident_started(identity)?;
                        Ok(grant)
                    })
                }),
            },
        )?;
        let status = || {
            airk_mcp::unified::observe_index_status(
                backend.clone(),
                identity.project,
                airk_mcp::read_attempt::ReadAttemptContext::for_tool(
                    "airk_status",
                    Default::default(),
                ),
            )
        };
        let waiting = status().await?;
        assert_eq!(waiting["isError"], false);
        assert_eq!(waiting["structuredContent"]["index_state"], "unknown");
        assert_eq!(
            waiting["structuredContent"]["index_error"]["code"],
            "memory_budget"
        );
        assert_eq!(
            waiting["structuredContent"]["requested_scope"]["confirmed"],
            false
        );

        // Let the same selection take its grant once enough memory is available.
        let role = protocol::role(identity.worker);
        let mut listener = local_ipc::Listener::bind(&local_ipc::endpoint(&root, &role)?)?;
        let worker = async {
            let mut stream = listener.accept().await?;
            let grant =
                local_ipc::read_message::<_, ConnectionGrant>(&mut stream, Duration::from_secs(3))
                    .await?
                    .context("missing selection grant")?;
            assert_eq!(grant.scope, Some(scope));
            local_ipc::write_message(&mut stream, &Accepted { identity }, Duration::from_secs(3))
                .await?;
            let query = local_ipc::read_message::<_, Query>(&mut stream, Duration::from_secs(3))
                .await?
                .context("missing status query")?;
            assert_eq!(query.tool, "airk_status");
            local_ipc::write_message(
                &mut stream,
                &protocol::QueryResult {
                    read_admission: None,
                    result: airk_mcp::unified::success(
                        json!({"index_state": "available", "publication": {"token": "ready"}}),
                    ),
                    status_receipt: Default::default(),
                    rebind: false,
                },
                Duration::from_secs(3),
            )
            .await
        };
        resources.lock().unwrap().reconfigure(config)?;
        let (response, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::try_join!(status(), worker)
        })
        .await??;
        assert_eq!(response["isError"], false);
        assert_eq!(response["structuredContent"]["index_state"], "available");
        assert_eq!(
            response["structuredContent"]["publication"]["token"],
            "ready"
        );
        assert!(response["structuredContent"].get("index_error").is_none());
        assert_eq!(resources.lock().unwrap().snapshot().resident_workers, 2);
        Ok(())
    }

    /// The selected connector is the only part of setup that this fixture holds.
    /// An ended read returns the real channel before a query can be submitted.
    #[tokio::test(start_paused = true)]
    async fn scoped_connection_setup_releases_its_channel_at_read_end() -> Result<()> {
        use airk_mcp::read_attempt::ReadAttemptContext;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::time::Instant as Timer;

        let root = airk_host::test_support::tempdir()?;
        for cancel in [false, true] {
            let entered = Arc::new(tokio::sync::Notify::new());
            let started = entered.clone();
            let calls = Arc::new(AtomicUsize::new(0));
            let counted = calls.clone();
            let index_id = "idx_01010101010101010101010101010101"
                .parse::<airk_core::index_catalog::IndexId>()?;
            let backend = selection_tools(
                root.path().into(),
                "44".repeat(32).parse()?,
                SelectionSession {
                    log_setup_failure: Arc::new(|_| {}),
                    window_selection: serde_json::from_value(json!({
                        "namespace": "0a".repeat(16), "expected_catalog_revision": 12,
                        "index_ids": [index_id], "project_ids": [],
                    }))?,
                    scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
                    index_id,
                    connect: Arc::new(move |_| {
                        let attempt = counted.fetch_add(1, Ordering::SeqCst);
                        started.notify_one();
                        Box::pin(async move {
                            if attempt == 0 {
                                std::future::pending().await
                            } else {
                                Err(ConnectionSetupPending::ResidentMemoryBudget.into())
                            }
                        })
                    }),
                },
            )?;
            let start = Timer::now();
            let context = ReadAttemptContext::new(
                (start + Duration::from_secs(3)).into_std(),
                Default::default(),
            );
            let call = backend.call_bound(
                "airk_status".into(),
                Default::default(),
                None,
                None,
                ChildOperation::Tool,
                Some(context.clone()),
            );
            let end = async {
                entered.notified().await;
                if cancel {
                    context.cancellation().cancel();
                }
            };
            let (reply, ()) = tokio::join!(call, end);
            let reply = reply?;
            assert_eq!(
                reply["structuredContent"]["error"]["code"],
                "read_attempt_expired"
            );
            assert_eq!(
                reply["structuredContent"]["error"]["query_submitted"],
                false
            );
            assert_eq!(reply["structuredContent"]["error"]["retryable"], true);
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            let elapsed = Timer::now() - start;
            if cancel {
                assert_eq!(elapsed, Duration::ZERO);
            } else {
                assert!((Duration::from_secs(3)..Duration::from_millis(3010)).contains(&elapsed));
            }

            // A capacity of one proves that the first call returned its permit,
            // even though the pool has spare physical slots.
            drop(tokio::time::timeout(Duration::from_secs(1), backend.state.acquire(1)).await?);
            let next = backend
                .call("airk_status".into(), Default::default())
                .await?;
            assert_eq!(next["isError"], false);
            assert_eq!(
                next["structuredContent"]["index_error"]["code"],
                "memory_budget"
            );
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_setup_budget_expiry_distinguishes_registry_and_other_setup_causes() -> Result<()> {
        use airk_mcp::read_attempt::ReadAttemptContext;
        use airk_store::service::registry::SavedScopeExpired;
        use tokio::time::Instant as Timer;

        let root = airk_host::test_support::tempdir()?;
        for (registry, expected_code, expected_log) in [
            (
                Some(true),
                "registry_busy",
                "scoped_connect_registry_observation_expired_os_none",
            ),
            (
                Some(false),
                "scoped_connection_unavailable",
                "scoped_connect_catalog_connection_busy_os_none",
            ),
            (
                None,
                "scoped_connection_unavailable",
                "scoped_connect_setup_deadline_os_none",
            ),
        ] {
            let index_id = "idx_01010101010101010101010101010101"
                .parse::<airk_core::index_catalog::IndexId>()?;
            let logged = Arc::new(std::sync::Mutex::new(Vec::new()));
            let captured = logged.clone();
            let backend = selection_tools(
                root.path().into(),
                "44".repeat(32).parse()?,
                SelectionSession {
                    log_setup_failure: Arc::new(move |code| {
                        captured.lock().unwrap().push(code.to_owned())
                    }),
                    window_selection: serde_json::from_value(json!({
                        "namespace": "0a".repeat(16), "expected_catalog_revision": 12,
                        "index_ids": [index_id], "project_ids": [],
                    }))?,
                    scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
                    index_id,
                    connect: Arc::new(move |_| {
                        Box::pin(async move {
                            let Some(registry) = registry else {
                                return std::future::pending().await;
                            };
                            tokio::time::sleep(Duration::from_secs(15)).await;
                            if registry {
                                Err(SavedScopeExpired.into())
                            } else {
                                Err(ConnectionSetupPending::Queue.into())
                            }
                        })
                    }),
                },
            )?;
            let start = Timer::now();
            let context = ReadAttemptContext::new(
                (start + Duration::from_secs(60)).into_std(),
                Default::default(),
            );
            let reply = backend
                .call_bound(
                    "airk_status".into(),
                    Default::default(),
                    None,
                    None,
                    ChildOperation::Tool,
                    Some(context),
                )
                .await?;
            let error = &reply["structuredContent"]["error"];
            assert_eq!(error["code"], expected_code);
            assert_eq!(error["retryable"], true);
            assert_eq!(error["query_submitted"], false);
            assert_eq!(logged.lock().unwrap().as_slice(), [expected_log]);
            assert!(
                (Duration::from_secs(30)..Duration::from_millis(30010))
                    .contains(&(Timer::now() - start))
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn private_index_status_preserves_native_setup_refusal() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let selection = serde_json::from_value(json!({
            "namespace": "0a".repeat(16), "expected_catalog_revision": 12,
            "index_ids": ["idx_01010101010101010101010101010101"],
            "project_ids": ["prj_02020202020202020202020202020202"],
        }))?;
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = calls.clone();
        let project = "44".repeat(32).parse()?;
        let backend = selection_tools(
            root.path().into(),
            project,
            SelectionSession {
                log_setup_failure: Arc::new(|_| {}),
                window_selection: selection,
                scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
                index_id: "idx_01010101010101010101010101010101".parse()?,
                connect: Arc::new(move |_| {
                    counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Box::pin(async { anyhow::bail!("private nonce and source path must not leak") })
                }),
            },
        )?;
        let expected = backend
            .call(
                "airk_status".into(),
                json!({"response_mode":"full"}).as_object().unwrap().clone(),
            )
            .await?;
        assert_eq!(expected["isError"], true, "{expected}");
        let requested = expected["structuredContent"]["requested_scope"]["selection"].clone();
        assert_eq!(requested["scope_identity"], "5c".repeat(32));
        assert!(requested.get("window_scope_selection").is_some());
        let actual = airk_mcp::unified::observe_index_status(
            backend.clone(),
            project,
            airk_mcp::read_attempt::ReadAttemptContext::for_tool("airk_status", Default::default()),
        )
        .await?;
        assert_eq!(
            actual, expected,
            "single-index selection must preserve the complete private status refusal"
        );
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "one connector invocation per native call; no static help or replay"
        );
        Ok(())
    }

    #[test]
    fn scoped_setup_log_uses_only_error_classes_and_numeric_os_codes() {
        use airk_supervisor::project_supervisor::ConnectionSetupPending;
        use std::io::{Error, ErrorKind};

        for (error, expected) in [
            (
                anyhow::Error::new(Error::from_raw_os_error(2)),
                "scoped_connect_io_not_found_os_2",
            ),
            (
                anyhow::Error::new(Error::from(ErrorKind::ConnectionReset)),
                "scoped_connect_io_connection_reset_os_none",
            ),
            (
                anyhow::Error::new(Error::from_raw_os_error(-99)),
                "scoped_connect_io_other_os_neg99",
            ),
            (
                anyhow::Error::new(ConnectionSetupPending::ResidentCapacity),
                "scoped_connect_project_capacity_busy_os_none",
            ),
            (
                anyhow::Error::new(RetrySetup::WorkerUnavailable),
                "scoped_connect_worker_unavailable_os_none",
            ),
            (
                anyhow::Error::new(RetrySetup::Deadline),
                "scoped_connect_setup_deadline_os_none",
            ),
            (
                anyhow::anyhow!("private endpoint and grant text"),
                "scoped_connect_other_os_none",
            ),
        ] {
            assert_eq!(
                setup_log_code(&error.context("private user path and token")),
                expected
            );
        }
    }

    /// N3 and §3.2 step 5: a refused selection connect echoes the window
    /// selection and its scope identity only. The error's text (which could
    /// name anything) and the grant's nonce or service instance never
    /// appear.
    #[test]
    fn a_selection_setup_failure_echoes_only_the_selection_and_its_identity() {
        let selection = json!({
            "namespace": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
            "expected_catalog_revision": 12,
            "index_ids": ["idx_01010101010101010101010101010101"],
            "project_ids": ["prj_02020202020202020202020202020202"],
        });
        let codes = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&codes);
        let session = SelectionSession {
            log_setup_failure: Arc::new(move |code| captured.lock().unwrap().push(code.to_owned())),
            window_selection: serde_json::from_value(selection.clone()).unwrap(),
            scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
            index_id: "idx_01010101010101010101010101010101".parse().unwrap(),
            connect: Arc::new(|_| -> SelectionGrantFuture {
                Box::pin(async {
                    Result::<airk_core::service::ConnectionGrant>::Err(anyhow::anyhow!("unused"))
                })
            }),
        };
        let nonce = "91".repeat(16);
        let instance = "e1".repeat(16);
        let error = anyhow::anyhow!("grant_nonce {nonce} service_instance {instance}");
        let body = selection_setup_rejection(&session, &error);
        assert_eq!(&*codes.lock().unwrap(), &["scoped_connect_other_os_none"]);
        let text = body.to_string();
        for secret in [
            nonce.as_str(),
            instance.as_str(),
            "grant_nonce",
            "service_instance",
        ] {
            assert!(!text.contains(secret), "{secret}: {text}");
        }
        let exhausted = anyhow::Error::new(
            airk_supervisor::project_supervisor::ConnectionSetupPending::RestartExhausted,
        );
        let refusal = selection_setup_rejection(&session, &exhausted);
        assert!(!setup_retryable(&exhausted));
        assert_eq!(
            refusal["structuredContent"]["error"],
            json!({
                "code": "worker_start_exhausted",
                "message": "Restore access to the folder and its index storage, then use Restart project to retry. If the worker still fails to start, review its startup log.",
                "retryable": false,
                "query_submitted": false,
            })
        );
        assert_eq!(
            refusal["structuredContent"]["requested_scope"],
            body["structuredContent"]["requested_scope"]
        );
        let expired = anyhow::Error::new(airk_store::service::registry::SavedScopeExpired);
        let refusal = selection_setup_rejection(&session, &expired);
        assert!(setup_retryable(&expired));
        assert_eq!(
            refusal["structuredContent"]["error"]["code"],
            "registry_busy"
        );
        assert_eq!(refusal["structuredContent"]["error"]["retry_after_ms"], 100);
        assert_eq!(
            &*codes.lock().unwrap(),
            &[
                "scoped_connect_other_os_none",
                "scoped_connect_worker_start_exhausted_os_none",
                "scoped_connect_registry_observation_expired_os_none",
            ]
        );
        let expected = json!({
            "error": {"code": "scoped_connection_unavailable", "retryable": false,
                "query_submitted": false},
            "requested_scope": {"confirmed": false, "selection": {
                "window_scope_selection": selection, "scope_identity": "5c".repeat(32)}},
        });
        assert_eq!(body["structuredContent"], expected);
        assert_eq!(body["isError"], true);
        let echoed: serde_json::Value =
            serde_json::from_str(body["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(echoed, expected);
    }

    /// A folder whose last start gave no answer has its own code only when the
    /// service marked the error for the owner. Without the mark each state is
    /// the general refusal, byte for byte. The mark changes neither whether the
    /// setup is retried nor what is logged, and a more exact state wins.
    #[test]
    fn a_folder_that_did_not_start_is_named_only_when_marked_for_the_owner() {
        use airk_core::service_resources::{FolderNotStarted, FolderStartsUsedUp};
        use airk_supervisor::project_supervisor::{
            ConnectionSetupPending as Pending, LastStartUnanswered, ProjectStartUnanswered,
            WorkerStartFailed,
        };
        let codes = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&codes);
        let session = SelectionSession {
            log_setup_failure: Arc::new(move |code| captured.lock().unwrap().push(code.to_owned())),
            window_selection: serde_json::from_value(json!({
                "namespace": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
                "expected_catalog_revision": 12,
                "index_ids": ["idx_01010101010101010101010101010101"],
                "project_ids": [],
            }))
            .unwrap(),
            scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
            index_id: "idx_01010101010101010101010101010101".parse().unwrap(),
            connect: Arc::new(|_| -> SelectionGrantFuture {
                Box::pin(async {
                    Result::<airk_core::service::ConnectionGrant>::Err(anyhow::anyhow!("unused"))
                })
            }),
        };
        let failed = || {
            anyhow::Error::new(std::sync::mpsc::RecvTimeoutError::Timeout)
                .context("project startup failed or timed out")
                .context(WorkerStartFailed)
        };
        let states: [(&dyn Fn() -> anyhow::Error, bool, &str); 3] = [
            (&failed, false, "scoped_connect_other_os_none"),
            (
                &|| Pending::Draining.into(),
                true,
                "scoped_connect_previous_workers_draining_os_none",
            ),
            (
                &|| Pending::RestartBackoff.into(),
                false,
                "scoped_connect_project_restart_backoff_os_none",
            ),
        ];
        for (state, retryable, logged) in states {
            let plain = state();
            let unmarked = state().context(ProjectStartUnanswered);
            let marked = state()
                .context(ProjectStartUnanswered)
                .context(FolderNotStarted);
            let replies = [&plain, &unmarked, &marked]
                .map(|error| selection_setup_rejection(&session, error));
            assert_eq!(replies[0].to_string(), replies[1].to_string());
            assert_eq!(
                replies[0]["structuredContent"]["error"]["code"],
                "scoped_connection_unavailable"
            );
            // Only the code differs.
            let mut expected = replies[0]["structuredContent"].clone();
            expected["error"]["code"] = json!("project_restart_backoff");
            assert_eq!(replies[2]["structuredContent"], expected);
            assert_eq!(expected["error"]["retryable"], retryable);
            for error in [&plain, &unmarked, &marked] {
                assert_eq!(setup_retryable(error), retryable, "{error:#}");
            }
            assert_eq!(codes.lock().unwrap().split_off(0), [logged; 3]);
        }
        // After the last allowed start the owner gets the refusal of used up
        // starts. The wait before it and the log stay those of the drain.
        let last = || anyhow::Error::new(Pending::Draining).context(LastStartUnanswered);
        let named = last().context(FolderStartsUsedUp);
        assert!(setup_retryable(&named) && setup_retryable(&last()));
        let replies = [
            Pending::RestartExhausted.into(),
            named,
            Pending::Draining.into(),
            last(),
        ]
        .map(|error: anyhow::Error| selection_setup_rejection(&session, &error).to_string());
        assert_eq!(replies[0], replies[1]);
        assert_eq!(replies[2], replies[3]);
        assert_ne!(replies[0], replies[2]);
        assert_eq!(
            codes.lock().unwrap().split_off(1),
            ["scoped_connect_previous_workers_draining_os_none"; 3]
        );
        for (error, code) in [
            (
                anyhow::Error::new(Pending::RestartExhausted),
                "worker_start_exhausted",
            ),
            (
                airk_core::catalog_management::FolderSaveReadPending.into(),
                "policy_applying",
            ),
            (
                airk_store::service::registry::SavedScopeExpired.into(),
                "registry_busy",
            ),
        ] {
            let reply = selection_setup_rejection(&session, &error.context(FolderNotStarted));
            assert_eq!(reply["structuredContent"]["error"]["code"], code);
        }
        for (error, code) in [
            (
                airk_core::catalog_management::FolderSaveReadPending.into(),
                "policy_applying",
            ),
            (
                airk_catalog_control::catalog_coordinator::CatalogRevisionChanged.into(),
                airk_core::catalog_management::CatalogRevisionChanged::CODE,
            ),
            (
                airk_store::service::registry::SavedScopeExpired.into(),
                "registry_busy",
            ),
        ] {
            let error: anyhow::Error = error;
            let reply = selection_setup_rejection(&session, &error.context(FolderStartsUsedUp));
            assert_eq!(reply["structuredContent"]["error"]["code"], code);
        }
    }

    /// User decision (6 December 2026): a full resident cap tells the user
    /// the cap and the next step. The structured and text views match, and
    /// the retry fields are the ordinary retryable setup failure's. A memory
    /// refusal keeps the bare code with no cap message.
    #[test]
    fn a_resident_cap_refusal_carries_the_cap_message_and_memory_refusals_do_not() {
        use airk_supervisor::project_supervisor::ConnectionSetupPending;
        let selection = json!({
            "namespace": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
            "expected_catalog_revision": 12,
            "index_ids": ["idx_01010101010101010101010101010101"],
            "project_ids": ["prj_02020202020202020202020202020202"],
        });
        let codes = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&codes);
        let session = SelectionSession {
            log_setup_failure: Arc::new(move |code| captured.lock().unwrap().push(code.to_owned())),
            window_selection: serde_json::from_value(selection.clone()).unwrap(),
            scope_identity: airk_core::identity::Sha256Digest::from_bytes([0x5c; 32]),
            index_id: "idx_01010101010101010101010101010101".parse().unwrap(),
            connect: Arc::new(|_| -> SelectionGrantFuture {
                Box::pin(async {
                    Result::<airk_core::service::ConnectionGrant>::Err(anyhow::anyhow!("unused"))
                })
            }),
        };
        let capped = anyhow::Error::new(ConnectionSetupPending::ResidentCap { resident_limit: 2 })
            .context("connection admission");
        let body = selection_setup_rejection(&session, &capped);
        let expected = json!({
            "error": {"code": "scoped_connection_unavailable", "retryable": true,
                "query_submitted": false, "retry_after_ms": 2000,
                "fresh_brokerage_required": true,
                "message": "This machine keeps 2 projects in memory at a time and another project is in use. Try again when it is idle, or choose a larger memory preset in AIRK's service resources.",
                "resident_limit": 2},
            "requested_scope": {"confirmed": false, "selection": {
                "window_scope_selection": selection, "scope_identity": "5c".repeat(32)}},
        });
        assert_eq!(body["structuredContent"], expected);
        let echoed: serde_json::Value =
            serde_json::from_str(body["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(echoed, expected);
        let memory = anyhow::Error::new(ConnectionSetupPending::ResidentCapacity);
        let body = selection_setup_rejection(&session, &memory);
        assert_eq!(body["structuredContent"]["error"]["retryable"], true);
        assert!(body["structuredContent"]["error"].get("message").is_none());
        assert!(
            body["structuredContent"]["error"]
                .get("resident_limit")
                .is_none()
        );
        assert_eq!(
            &*codes.lock().unwrap(),
            &[
                "scoped_connect_project_capacity_busy_os_none",
                "scoped_connect_project_capacity_busy_os_none"
            ]
        );
    }
}

#[cfg(test)]
mod source_observation_tests {
    use super::*;

    #[tokio::test]
    async fn queued_channel_uses_current_capacity_after_a_live_increase() {
        let pool = ChannelPool::default();
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(pool.acquire(4).await);
        }
        let mut queued = Box::pin(pool.acquire(4));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(queued.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        // The new caller publishes the increased limit before either queued
        // caller can obtain a channel; the first four channels remain leased.
        let mut increased = Box::pin(pool.acquire(16));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(increased.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        let old_policy = queued.await;
        let new_policy = increased.await;
        assert_eq!(pool.capacity.available_permits(), 10);
        drop((old_policy, new_policy, held));
        assert_eq!(pool.capacity.available_permits(), 16);
    }

    fn fence(namespace: u8, revision: u64) -> SourceFence {
        SourceFence {
            namespace: airk_core::identity::Incarnation::from_bytes([namespace; 16]),
            revision,
            project: "ab".repeat(32).parse().unwrap(),
            fencing_generation: 1,
        }
    }

    #[test]
    fn revision_namespace_and_generation_are_cache_scope_not_mutable_authority() {
        let old = fence(1, 9);
        let value = airk_mcp::unified::success(serde_json::json!({
            "index_state":"available", "publication":{"token":"saved"}
        }));
        let cached = CachedStatus::new(CacheScope::Source(old), &value).unwrap();
        for changed in [
            fence(2, 9),
            fence(1, 10),
            SourceFence {
                fencing_generation: 2,
                ..old
            },
        ] {
            assert!(
                cached
                    .reply(CacheScope::Source(changed), cached.captured, true)
                    .is_none()
            );
        }
        assert!(
            cached
                .reply(
                    CacheScope::Source(old),
                    cached.captured + Duration::from_secs(5),
                    true
                )
                .is_none()
        );
    }

    #[tokio::test]
    async fn replaced_source_observation_is_unsubmitted_without_evidence_mutex() -> Result<()> {
        let control = airk_host::test_support::tempdir()?;
        let old = fence(1, 9);
        let backend = source_tools(control.path().into(), old.project);
        backend.status.source_scope(fence(1, 10));
        let guard = backend.state.lock().await;
        let reply = backend
            .call_observed("airk_status".into(), serde_json::Map::new(), old)
            .await?;
        let detail: serde_json::Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(detail["error"]["query_submitted"], false);
        assert!(guard.connection.is_none());
        assert!(std::fs::read_dir(control.path())?.next().is_none());
        Ok(())
    }

    #[tokio::test]
    async fn observed_cache_hit_does_not_reopen_registry_and_retains_age() -> Result<()> {
        let control = airk_host::test_support::tempdir()?;
        let scope = fence(1, 9);
        let backend = source_tools(control.path().into(), scope.project);
        let value = airk_mcp::unified::success(serde_json::json!({
            "index_state":"available", "publication":{"token":"saved"}
        }));
        let mut cached = CachedStatus::new(CacheScope::Source(scope), &value).unwrap();
        cached.captured -= Duration::from_secs(1);
        let timestamp = cached.observed_unix_ms;
        backend.status.seed(cached);
        // Hold the same mutex that a long evidence query owns. Scalar cache
        // reads must complete without acquiring it or reopening the registry.
        let guard = backend.state.lock().await;
        let reply = backend
            .call_observed("airk_status".into(), serde_json::Map::new(), scope)
            .await?;
        let body: serde_json::Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(body["cached"], true);
        assert_eq!(body["observed_unix_ms"], timestamp);
        assert!(body["cache_age_ms"].as_u64().unwrap() >= 1000);
        assert!(guard.connection.is_none());
        assert!(std::fs::read_dir(control.path())?.next().is_none());
        Ok(())
    }

    #[tokio::test]
    async fn frontend_close_retires_bounded_evidence_waiters_without_submitting() -> Result<()> {
        let control = airk_host::test_support::tempdir()?;
        let scope = fence(1, 9);
        let backend = source_tools(control.path().into(), scope.project);
        backend.status.source_scope(scope);
        let mut held = Vec::new();
        for _ in 0..16 {
            held.push(backend.state.lock().await);
        }
        let mut pending: Vec<_> = (0..128)
            .map(|_| {
                Box::pin(backend.call_observed(
                    "fixture_worker_query".into(),
                    Default::default(),
                    scope,
                ))
            })
            .collect();
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        for call in &mut pending {
            assert!(call.as_mut().poll(&mut context).is_pending());
        }
        assert_eq!(backend.state_waiters.available_permits(), 0);
        let refused = backend
            .call_observed("fixture_worker_query".into(), Default::default(), scope)
            .await?;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(
                refused["content"][0]["text"].as_str().unwrap()
            )?["error"]["query_submitted"],
            false
        );
        backend.status.close();
        for call in pending {
            let reply = call.await?;
            let body: serde_json::Value =
                serde_json::from_str(reply["content"][0]["text"].as_str().unwrap())?;
            assert_eq!(body["error"]["reason"], "draining");
            assert_eq!(body["error"]["query_submitted"], false);
        }
        assert_eq!(backend.state_waiters.available_permits(), 128);
        assert!(held.iter().all(|state| state.connection.is_none()));
        assert!(std::fs::read_dir(control.path())?.next().is_none());
        Ok(())
    }
}

#[cfg(test)]
mod source_cache_return_age_tests {
    use super::*;
    #[tokio::test]
    async fn expired_source_observation_cannot_hit_fresh_status_after_backend_wait() -> Result<()> {
        let control = airk_host::test_support::tempdir()?;
        let fence = SourceFence {
            namespace: airk_core::identity::Incarnation::from_bytes([81; 16]),
            revision: 1,
            project: "ab".repeat(32).parse()?,
            fencing_generation: 1,
        };
        let backend = source_tools(control.path().into(), fence.project);
        let state = backend.state.lock().await;
        backend.status.seed(
            CachedStatus::new(
                CacheScope::Source(fence),
                &airk_mcp::unified::success(
                    serde_json::json!({"index_state":"available","publication":{"token":"saved"}}),
                ),
            )
            .unwrap(),
        );
        let reply = backend
            .call_observed_until(
                "airk_status".into(),
                serde_json::Map::new(),
                fence,
                Instant::now(),
            )
            .await?;
        assert!(state.connection.is_none());
        drop(state);
        let detail: serde_json::Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(detail["error"]["query_submitted"], false);
        assert_eq!(detail["error"]["retryable"], true);
        assert!(backend.state.lock().await.connection.is_none());
        assert!(std::fs::read_dir(control.path())?.next().is_none());
        Ok(())
    }
}

#[cfg(test)]
mod source_brokerage_ipc_tests {
    use super::*;
    use airk_core::{
        identity::Incarnation,
        service::{ConnectionGrant, ControlRequest, ServiceHealth, WorkerIdentity},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Peer {
        broker: tokio::task::JoinHandle<Result<()>>,
        worker: tokio::task::JoinHandle<Result<()>>,
        broker_began: Arc<tokio::sync::Notify>,
        broker_release: Arc<tokio::sync::Notify>,
        query_began: Arc<tokio::sync::Notify>,
        query_release: Arc<tokio::sync::Notify>,
        queries: Arc<AtomicUsize>,
        receipt: airk_mcp::response::StatusReceipt,
        control_calls: Arc<AtomicUsize>,
        handshakes: Arc<AtomicUsize>,
        received_receipts: Arc<std::sync::Mutex<Vec<airk_mcp::response::StatusReceipt>>>,
        received_options: Arc<std::sync::Mutex<Vec<serde_json::Map<String, serde_json::Value>>>>,
    }
    fn fence(generation: u64, revision: u64) -> SourceFence {
        SourceFence {
            namespace: Incarnation::from_bytes([101; 16]),
            revision,
            project: "ab".repeat(32).parse().unwrap(),
            fencing_generation: generation,
        }
    }
    // Real same-user control and worker transports; the peer implements only
    // Health/Connect/grant acceptance and records actual submitted Query frames.
    fn peer(
        root: &Path,
        old: SourceFence,
        generation: u64,
        pause_broker: bool,
        pause_reply: bool,
    ) -> Result<Peer> {
        peer_with_options(root, old, generation, pause_broker, pause_reply, false)
    }
    fn peer_with_options(
        root: &Path,
        old: SourceFence,
        generation: u64,
        pause_broker: bool,
        pause_reply: bool,
        render_options: bool,
    ) -> Result<Peer> {
        local_ipc::prepare_root(root)?;
        let mut control = local_ipc::Listener::bind(&local_ipc::endpoint(root, "control")?)?;
        let identity = WorkerIdentity {
            service: Incarnation::from_bytes([102; 16]),
            worker: Incarnation::from_bytes([103; 16]),
            project: old.project,
            fencing_generation: generation,
        };
        let role = protocol::role(identity.worker);
        let mut worker = local_ipc::Listener::bind(&local_ipc::endpoint(root, &role)?)?;
        let grant = ConnectionGrant {
            scope: None,
            protocol: PROTOCOL_VERSION,
            identity,
            caller: local_ipc::caller_identity()?,
            token: "cd".repeat(32).parse()?,
            ttl_ms: 5000,
            client: airk_core::usage::ClientFamily::Unknown,
        };
        let health = ServiceHealth {
            catalog_clock: None,
            storage_formats: None,
            build: None,
            build_error: None,
            previous_exit: None,
            logs: airk_core::service_logs::LogTelemetry {
                available: false,
                dropped_records: 0,
                write_failures: 0,
            },
            version: env!("CARGO_PKG_VERSION").into(),
            protocol: PROTOCOL_VERSION,
            instance: identity.service,
            process_id: std::process::id(),
            executable_sha256: "00".repeat(32),
            runtime_sha256: None,
            user: local_ipc::current_user()?,
            uptime_ms: 0,
            policy: airk_kernel::service_broker::Broker::new(identity.service, Default::default())?
                .status(Instant::now()),
        };
        let broker_began = Arc::new(tokio::sync::Notify::new());
        let broker_release = Arc::new(tokio::sync::Notify::new());
        let began = broker_began.clone();
        let release = broker_release.clone();
        let control_calls = Arc::new(AtomicUsize::new(0));
        let counted_control = control_calls.clone();
        let broker = tokio::spawn(async move {
            let mut stream = control.accept().await?;
            let request: ControlRequest =
                local_ipc::read_message(&mut stream, Duration::from_secs(5))
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("health request missing"))?;
            counted_control.fetch_add(1, Ordering::SeqCst);
            ensure!(
                matches!(request.method, ControlMethod::Health),
                "unexpected control request"
            );
            local_ipc::write_message(
                &mut stream,
                &ControlResponse::Health {
                    observation: Box::new(health),
                },
                Duration::from_secs(5),
            )
            .await?;
            drop(stream);
            let mut stream = control.accept().await?;
            let request: ControlRequest =
                local_ipc::read_message(&mut stream, Duration::from_secs(5))
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("Connect missing"))?;
            ensure!(
                matches!(request.method,ControlMethod::Connect { project } if project==identity.project),
                "unexpected brokerage"
            );
            counted_control.fetch_add(1, Ordering::SeqCst);
            began.notify_one();
            if pause_broker {
                release.notified().await;
            }
            local_ipc::write_message(
                &mut stream,
                &ControlResponse::Connection { role, grant },
                Duration::from_secs(5),
            )
            .await?;
            Ok(())
        });
        let query_began = Arc::new(tokio::sync::Notify::new());
        let query_release = Arc::new(tokio::sync::Notify::new());
        let queries = Arc::new(AtomicUsize::new(0));
        let counted = queries.clone();
        let began = query_began.clone();
        let release = query_release.clone();
        let receipt: airk_mcp::response::StatusReceipt = serde_json::from_value(
            serde_json::json!({"schema":"airk.status.receipt/2","freshness":"ef".repeat(32)}),
        )?;
        let received_receipts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded_receipts = received_receipts.clone();
        let received_options = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded_options = received_options.clone();
        let handshakes = Arc::new(AtomicUsize::new(0));
        let counted_handshakes = handshakes.clone();
        let worker = tokio::spawn(async move {
            let mut stream = worker.accept().await?;
            let observed: ConnectionGrant =
                local_ipc::read_message(&mut stream, Duration::from_secs(5))
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("grant missing"))?;
            ensure!(observed.identity == identity, "grant identity changed");
            counted_handshakes.fetch_add(1, Ordering::SeqCst);
            local_ipc::write_message(&mut stream, &Accepted { identity }, Duration::from_secs(5))
                .await?;
            while let Some(query) =
                local_ipc::read_message::<_, Query>(&mut stream, Duration::from_secs(5)).await?
            {
                recorded_receipts.lock().unwrap().push(query.status_receipt);
                recorded_options
                    .lock()
                    .unwrap()
                    .push(query.arguments.clone());
                counted.fetch_add(1, Ordering::SeqCst);
                began.notify_one();
                if pause_reply {
                    release.notified().await;
                }
                // Distinct wire fixtures exercise the owner's rendering key;
                // native response-policy tests establish the real generation rule.
                let mut rendered = serde_json::json!({"index_state":"available","publication":{"token":"original-query"},
                    "freshness":{"describes":"folder","state":"unknown","reason":"watch_gap","checked_unix_ms":1}});
                if render_options
                    && query
                        .arguments
                        .get("response_mode")
                        .and_then(|value| value.as_str())
                        == Some("full")
                {
                    rendered["generation"] = 17.into();
                }
                local_ipc::write_message(
                    &mut stream,
                    &protocol::QueryResult {
                        read_admission: None,
                        result: airk_mcp::unified::success(rendered),
                        status_receipt: receipt,
                        rebind: false,
                    },
                    Duration::from_secs(5),
                )
                .await?;
            }
            Ok(())
        });
        Ok(Peer {
            broker,
            worker,
            broker_began,
            broker_release,
            query_began,
            query_release,
            queries,
            receipt,
            received_receipts,
            received_options,
            control_calls,
            handshakes,
        })
    }
    fn body(reply: &serde_json::Value) -> Result<serde_json::Value> {
        Ok(serde_json::from_str(
            reply["content"][0]["text"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("reply body missing"))?,
        )?)
    }
    #[tokio::test]
    async fn superseded_during_actual_brokerage_never_submits_query_or_installs_receipt()
    -> Result<()> {
        for newer in [fence(1, 10), fence(2, 9)] {
            let owner = airk_host::test_support::tempdir()?;
            let root = owner.path().join("runtime");
            let old = fence(1, 9);
            let peer = peer(&root, old, 2, true, false)?;
            let backend = source_tools(root.clone(), old.project);
            backend.status.source_scope(old);
            let mut request = backend.call_observed("airk_status".into(), Default::default(), old);
            tokio::select! { _=peer.broker_began.notified()=>{}, result=&mut request=>anyhow::bail!("broker did not block: {result:?}") }
            assert!(backend.accept_source_fence(newer));
            backend.status.source_scope(newer);
            peer.broker_release.notify_one();
            let reply = request.await?;
            {
                let state = backend.state.lock().await;
                assert!(state.connection.is_none());
                assert!(backend.status.cache_empty());
                assert_eq!(state.status_receipt, Default::default());
            }
            drop(backend);
            peer.broker.await??;
            peer.worker.await??;
            assert_eq!(peer.queries.load(Ordering::SeqCst), 0);
            assert_eq!(body(&reply)?["error"]["query_submitted"], false);
            assert_eq!(body(&reply)?["error"]["retryable"], true);
        }
        Ok(())
    }
    #[tokio::test]
    async fn cold_newer_grant_submits_but_newer_observed_epoch_discards_retained_channel()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let old = fence(0, 9);
        let peer = peer(&root, old, 2, false, false)?;
        let backend = source_tools(root.clone(), old.project);
        backend.status.source_scope(old); // actual RootNative selector binds the shared owner before dispatch
        let first = backend
            .call_observed("fixture_worker_query".into(), Default::default(), old)
            .await?;
        assert_eq!(body(&first)?["index_state"], "available");
        peer.broker.await??; // No broker remains; a known stale channel must not hide that fact.
        {
            let state = backend.state.lock().await;
            let connection = state.connection.as_ref().unwrap();
            assert_eq!(connection.identity.fencing_generation, 2);
            assert!(connection.reusable_for_source(old, Instant::now()));
            assert!(connection.reusable_for_source(fence(2, 10), Instant::now()));
            assert!(!connection.reusable_for_source(fence(3, 11), Instant::now()));
        }
        backend.status.source_scope(fence(3, 11));
        let second = backend
            .call_observed(
                "fixture_worker_query".into(),
                Default::default(),
                fence(3, 11),
            )
            .await?;
        assert_eq!(second["isError"], true, "{second}");
        let refused = body(&second)?;
        assert_eq!(refused["error"]["code"], "direct_query_setup");
        assert_eq!(refused["error"]["query_submitted"], false);
        assert!(
            !refused
                .as_object()
                .is_some_and(|body| body.contains_key("publication"))
        );
        assert_eq!(
            backend.state.lock().await.status_receipt,
            peer.receipt,
            "logical complete receipt survives channel invalidation"
        );
        drop(backend);
        peer.worker.await??;
        assert_eq!(
            peer.queries.load(Ordering::SeqCst),
            1,
            "no query may use the known superseded channel"
        );
        Ok(())
    }
    #[tokio::test]
    async fn submitted_old_reply_preserves_own_receipt_but_cannot_repopulate_source_status_cache()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let old = fence(1, 9);
        let peer = peer(&root, old, 1, false, true)?;
        let backend = source_tools(root.clone(), old.project);
        backend.status.source_scope(old); // actual RootNative selector binds the shared owner before dispatch
        let mut request =
            backend.call_observed("fixture_worker_query".into(), Default::default(), old);
        tokio::select! { _=peer.query_began.notified()=>{}, result=&mut request=>anyhow::bail!("query did not block: {result:?}") }
        assert!(backend.accept_source_fence(fence(2, 10)));
        backend.status.source_scope(fence(2, 10));
        peer.query_release.notify_one();
        let reply = request.await?;
        assert_eq!(body(&reply)?["publication"]["token"], "original-query");
        {
            let state = backend.state.lock().await;
            assert!(backend.status.cache_empty());
            assert_eq!(state.status_receipt, peer.receipt);
        }
        drop(backend);
        peer.broker.await??;
        peer.worker.await??;
        assert_eq!(
            peer.queries.load(Ordering::SeqCst),
            1,
            "submitted reads must never replay"
        );
        Ok(())
    }
    #[tokio::test]
    async fn submitted_obsolete_status_never_adopts_receipt_or_caches_or_replays() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let old = fence(1, 9);
        let peer = peer(&root, old, 1, false, true)?;
        let backend = source_tools(root, old.project);
        backend.status.source_scope(old);
        let mut request = backend.call_observed("airk_status".into(), Default::default(), old);
        tokio::select! {_=peer.query_began.notified()=>{},result=&mut request=>anyhow::bail!("status query did not block: {result:?}")}
        let replacement = fence(2, 10);
        assert!(backend.accept_source_fence(replacement));
        backend.status.source_scope(replacement);
        peer.query_release.notify_one();
        let reply = request.await?;
        assert_eq!(
            body(&reply)?["error"]["code"],
            "status_observation_superseded"
        );
        assert_eq!(body(&reply)?["error"]["query_submitted"], true);
        assert_eq!(backend.status.receipt(), Default::default());
        assert!(backend.status.cache_empty());
        backend.status.shutdown().await?;
        drop(backend);
        peer.broker.await??;
        peer.worker.await??;
        assert_eq!(peer.queries.load(Ordering::SeqCst), 1);
        Ok(())
    }

    #[tokio::test]
    async fn submitted_status_scalar_invalidation_returns_original_snapshot_without_replay()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let observed = fence(1, 9);
        let peer = peer(&root, observed, 1, false, true)?;
        let backend = source_tools(root, observed.project);
        backend.status.source_scope(observed);
        let mut request = backend.call_observed("airk_status".into(), Default::default(), observed);
        tokio::select! {
            _ = peer.query_began.notified() => {},
            result = &mut request => anyhow::bail!("status query did not block: {result:?}")
        }
        // Model an evidence read finishing while the actual status Query waits.
        backend.status.invalidate();
        peer.query_release.notify_one();
        let reply = request.await?;
        let result = body(&reply)?;
        assert_eq!(reply["isError"], false, "{reply}");
        assert_eq!(reply["structuredContent"], result);
        assert_eq!(result["index_state"], "available");
        assert_eq!(result["publication"]["token"], "original-query");
        assert_eq!(result["status_observation"]["superseded"], true);
        assert!(result["observed_unix_ms"].is_u64());
        assert_eq!(result["cached"], false);
        assert_eq!(backend.status.receipt(), Default::default());
        assert!(backend.status.cache_empty());
        assert_eq!(peer.queries.load(Ordering::SeqCst), 1);
        backend.status.shutdown().await?;
        drop(backend);
        peer.broker.await??;
        peer.worker.await??;
        Ok(())
    }

    #[tokio::test]
    async fn pinned_evidence_first_receipt_is_sent_on_first_independent_status_connection()
    -> Result<()> {
        use airk_core::service::ProjectRegistration;
        use airk_store::service::registry::ServiceRegistry;
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        local_ipc::prepare_root(&root)?;
        let project = ProjectRegistration::new(
            owner.path().join("source").to_string_lossy().into_owned(),
            owner.path().join("data").to_string_lossy().into_owned(),
            "fixture".into(),
        )?;
        let namespace = Incarnation::from_bytes([101; 16]);
        let mut registry = ServiceRegistry::open(&root, namespace)?;
        registry.register(&project)?;
        drop(registry);
        let mut observed = fence(0, 1);
        observed.project = project.binding;
        let first = peer(&root, observed, 1, false, false)?;
        let backend = source_tools(root.clone(), project.binding);
        let reply = airk_mcp::remote::RemoteTools::call(
            &*backend,
            "airk_read_file".into(),
            Default::default(),
        )
        .await?;
        assert_eq!(body(&reply)?["publication"]["token"], "original-query");
        assert_eq!(backend.status.receipt(), first.receipt);
        backend.state.lock().await.connection = None;
        first.broker.await??;
        first.worker.await??;
        let second = peer(&root, observed, 1, false, false)?;
        let reply = airk_mcp::remote::RemoteTools::call(
            &*backend,
            "airk_status".into(),
            Default::default(),
        )
        .await?;
        assert_eq!(body(&reply)?["index_state"], "available");
        assert_eq!(&*second.received_receipts.lock().unwrap(), &[first.receipt]);
        backend.status.shutdown().await?;
        drop(backend);
        second.broker.await??;
        second.worker.await??;
        Ok(())
    }

    #[tokio::test]
    async fn namespace_replaced_during_actual_status_brokerage_never_submits_or_carries_receipt()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let old = fence(1, 9);
        let peer = peer(&root, old, 1, true, false)?;
        let backend = source_tools(root, old.project);
        backend.status.source_scope(old);
        // A previously observed logical receipt belongs only to this old scope.
        backend.status.observed_receipt(peer.receipt);
        let mut request = backend.call_observed("airk_status".into(), Default::default(), old);
        tokio::select! {_=peer.broker_began.notified()=>{},result=&mut request=>anyhow::bail!("status brokerage did not block: {result:?}")}
        let mut replacement = old;
        replacement.namespace = Incarnation::from_bytes([104; 16]);
        backend.status.source_scope(replacement); // serialized selector accepted replacement namespace
        peer.broker_release.notify_one();
        let reply = request.await?;
        assert_eq!(body(&reply)?["error"]["query_submitted"], false);
        assert_eq!(backend.status.receipt(), Default::default());
        assert!(backend.status.cache_empty());
        backend.status.shutdown().await?;
        drop(backend);
        peer.broker.await??;
        peer.worker.await??;
        assert_eq!(peer.queries.load(Ordering::SeqCst), 0);
        Ok(())
    }

    #[tokio::test]
    async fn consecutive_status_misses_reuse_healthy_private_channel_after_scalar_invalidation()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let observed = fence(0, 9);
        let peer = peer(&root, observed, 2, false, false)?;
        let backend = source_tools(root, observed.project);
        backend.status.source_scope(observed);
        let first = backend
            .call_observed("airk_status".into(), Default::default(), observed)
            .await?;
        assert_eq!(body(&first)?["index_state"], "available");
        peer.broker.await??; // No broker remains: a second miss must use the valid private channel.
        backend.status.invalidate();
        let second = backend
            .call_observed("airk_status".into(), Default::default(), observed)
            .await?;
        assert_eq!(body(&second)?["index_state"], "available");
        assert_eq!(body(&second)?["cached"], false);
        assert_eq!(
            peer.control_calls.load(Ordering::SeqCst),
            2,
            "one Health and one Connect"
        );
        assert_eq!(
            peer.handshakes.load(Ordering::SeqCst),
            1,
            "one grant/Accepted exchange"
        );
        assert_eq!(
            peer.queries.load(Ordering::SeqCst),
            2,
            "one submitted Query per miss"
        );
        backend.status.shutdown().await?;
        drop(backend);
        peer.worker.await??;
        Ok(())
    }

    #[tokio::test]
    async fn private_status_channel_refuses_known_newer_worker_and_expired_authorization()
    -> Result<()> {
        for expired in [false, true] {
            let owner = airk_host::test_support::tempdir()?;
            let root = owner.path().join("runtime");
            let old = fence(0, 9);
            let peer = peer(&root, old, 2, false, false)?;
            let backend = source_tools(root, old.project);
            backend.status.source_scope(old);
            backend
                .call_observed("airk_status".into(), Default::default(), old)
                .await?;
            peer.broker.await??;
            let next = if expired {
                backend.status.expire_channel();
                old
            } else {
                let next = fence(3, 10);
                backend.status.source_scope(next);
                next
            };
            backend.status.invalidate();
            let reply = backend
                .call_observed("airk_status".into(), Default::default(), next)
                .await?;
            assert_eq!(
                body(&reply)?["index_error"]["code"],
                "index_worker_unavailable"
            );
            assert!(backend.status.channel_empty().await);
            assert_eq!(
                peer.queries.load(Ordering::SeqCst),
                1,
                "known stale channel submitted a Query"
            );
            backend.status.shutdown().await?;
            drop(backend);
            peer.worker.await??;
        }
        Ok(())
    }
    #[tokio::test]
    async fn uncertain_private_status_exchange_is_discarded_without_replay_then_fresh_call_can_recover()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let observed = fence(0, 9);
        let first = peer(&root, observed, 2, false, false)?;
        let backend = source_tools(root.clone(), observed.project);
        backend.status.source_scope(observed);
        backend
            .call_observed("airk_status".into(), Default::default(), observed)
            .await?;
        first.broker.await??;
        first.worker.abort();
        assert!(first.worker.await.unwrap_err().is_cancelled());
        backend.status.invalidate();
        assert!(
            backend
                .call_observed("airk_status".into(), Default::default(), observed)
                .await
                .is_err()
        );
        assert!(backend.status.channel_empty().await);
        assert_eq!(first.queries.load(Ordering::SeqCst), 1);
        let second = peer(&root, observed, 2, false, false)?;
        let reply = backend
            .call_observed("airk_status".into(), Default::default(), observed)
            .await?;
        assert_eq!(body(&reply)?["index_state"], "available");
        assert_eq!(second.queries.load(Ordering::SeqCst), 1);
        backend.status.shutdown().await?;
        drop(backend);
        second.broker.await??;
        second.worker.await??;
        Ok(())
    }
    #[tokio::test]
    async fn source_and_pinned_status_cache_keys_rendered_options_and_reuses_transport()
    -> Result<()> {
        use airk_core::service::ProjectRegistration;
        use airk_store::service::registry::ServiceRegistry;
        for pinned in [false, true] {
            let owner = airk_host::test_support::tempdir()?;
            let root = owner.path().join("runtime");
            local_ipc::prepare_root(&root)?;
            let mut observed = fence(0, 9);
            if pinned {
                let project = ProjectRegistration::new(
                    "/option-source".into(),
                    "/option-data".into(),
                    "fixture".into(),
                )?;
                let mut registry = ServiceRegistry::open(&root, observed.namespace)?;
                registry.register(&project)?;
                observed.project = project.binding;
            }
            let peer = peer_with_options(&root, observed, 2, false, false, true)?;
            let backend = source_tools(root, observed.project);
            if !pinned {
                backend.status.source_scope(observed);
            }
            let options = [
                serde_json::json!({}),
                serde_json::json!({"response_mode":"full"}),
                serde_json::json!({}),
                serde_json::json!({"include_status":true}),
                serde_json::json!({"include_status":true}),
            ];
            let mut captured = None;
            for (index, options) in options.iter().enumerate() {
                let arguments = options.as_object().unwrap().clone();
                let reply = if pinned {
                    airk_mcp::remote::RemoteTools::call(&*backend, "airk_status".into(), arguments)
                        .await?
                } else {
                    backend
                        .call_observed("airk_status".into(), arguments, observed)
                        .await?
                };
                let value = body(&reply)?;
                assert_eq!(value["index_state"], "available");
                assert_eq!(
                    value.get("generation").is_some(),
                    index == 1,
                    "wrong rendered mode at request {index}"
                );
                assert_eq!(
                    value["cached"],
                    index == 4,
                    "option changes must genuinely observe, same options must hit"
                );
                if index == 3 {
                    captured = Some(value["observed_unix_ms"].clone());
                }
                if index == 4 {
                    assert_eq!(Some(value["observed_unix_ms"].clone()), captured);
                }
            }
            assert_eq!(
                &*peer.received_options.lock().unwrap(),
                &options[..4]
                    .iter()
                    .map(|value| value.as_object().unwrap().clone())
                    .collect::<Vec<_>>()
            );
            assert_eq!(peer.control_calls.load(Ordering::SeqCst), 2);
            assert_eq!(peer.handshakes.load(Ordering::SeqCst), 1);
            assert_eq!(peer.queries.load(Ordering::SeqCst), 4);
            backend.status.shutdown().await?;
            drop(backend);
            peer.broker.await??;
            peer.worker.await??;
        }
        Ok(())
    }
    #[tokio::test]
    async fn newly_observed_namespace_never_submits_on_fresh_old_evidence_channel() -> Result<()> {
        for pinned in [true, false] {
            let owner = airk_host::test_support::tempdir()?;
            let root = owner.path().join("runtime");
            let old = fence(1, 9);
            let peer = peer(&root, old, 1, false, false)?;
            let backend = source_tools(root, old.project);
            if pinned {
                backend.status.seed(CachedStatus::new(CacheScope::Registered(old),&airk_mcp::unified::success(serde_json::json!({"index_state":"available","publication":{"token":"old"}}))).unwrap());
            } else {
                backend.status.source_scope(old);
            }
            if pinned {
                airk_mcp::remote::RemoteTools::call(
                    &*backend,
                    "airk_read_file".into(),
                    Default::default(),
                )
                .await?;
            } else {
                backend
                    .call_observed("fixture_worker_query".into(), Default::default(), old)
                    .await?;
            }
            peer.broker.await??;
            assert_eq!(peer.queries.load(Ordering::SeqCst), 1);
            assert!(
                backend
                    .state
                    .lock()
                    .await
                    .connection
                    .as_ref()
                    .unwrap()
                    .reusable(Instant::now())
            );
            let mut replacement = old;
            replacement.namespace = Incarnation::from_bytes([104; 16]);
            // The status observation has authenticated the replacement domain.
            // Keep the old worker transport alive to prove known-fence refusal,
            // not incidental EOF/idle expiry or a retry after an uncertain write.
            if pinned {
                backend.status.seed(CachedStatus::new(CacheScope::Registered(replacement),&airk_mcp::unified::success(serde_json::json!({"index_state":"available","publication":{"token":"replacement"}}))).unwrap());
            } else {
                backend.status.source_scope(replacement);
            }
            let _result = if pinned {
                airk_mcp::remote::RemoteTools::call(
                    &*backend,
                    "fixture_worker_query".into(),
                    Default::default(),
                )
                .await
            } else {
                backend
                    .call_observed("fixture_worker_query".into(), Default::default(), old)
                    .await
            };
            assert_eq!(
                peer.queries.load(Ordering::SeqCst),
                1,
                "known replacement must prevent any additional old-channel Query"
            );
            backend.status.shutdown().await?;
            drop(backend);
            peer.worker.await??;
        }
        Ok(())
    }
}

#[cfg(test)]
mod shared_authority_ipc_tests;

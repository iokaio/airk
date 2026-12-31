// SPDX-License-Identifier: Apache-2.0
//! Native foreground service control loop, independent of project stores and queries.
use crate::local_ipc::{self, Listener, Stream};
use crate::service_management::UnregisteredAdministrativeBinding;
use airk_core::identity::Incarnation;
use airk_core::service::{
    ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION, ServiceHealth,
};
use airk_kernel::service_broker::{Broker, BrokerLimits, new_instance_id};
use anyhow::{Context, Result, ensure};
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, Semaphore},
    task::JoinSet,
};
mod agent_plane;
mod agent_settings;
mod agent_usage;
mod agents;
mod browser_evidence;
pub(crate) mod checkpoint;
mod configuration;
mod evidence_read;
/// The `EvidenceRead` delivery seam of a disposable I4 service (tests only).
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub use evidence_read::delivery_gate::ENV as EVIDENCE_DELIVERY_GATE_ENV;
mod first_start;
mod folders;
pub(crate) use folders::shown as display_path;
mod http;
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
mod i4_fixture;
mod journal;
mod keep_running;
mod lifecycle;
mod location_tree;
mod login;
mod missing_exclusions;
mod native_admin;
mod open_reads;
mod policy_writer;
mod read_delivery;
mod registration;
mod resolve;
mod root_probes;
mod scope_grant;
mod scoped_logs;
mod setup_preview;
mod source_delivery;
mod stop_budget;
mod storage;
mod terminal;
#[cfg(test)]
mod terminal_tests;
mod tools_call;
mod window_plane;

fn connection_failure_code<'a>(error: &anyhow::Error, fallback: &'a str) -> &'a str {
    if error.is::<tools_call::RegistrySetupBusy>()
        || airk_store::service::registry::source_scope_retryable(error)
    {
        "registry_busy"
    } else if error
        .downcast_ref::<airk_catalog_control::catalog_coordinator::CatalogRevisionChanged>()
        .is_some()
    {
        "catalog_revision_changed"
    } else if error
        .downcast_ref::<airk_catalog_control::catalog_coordinator::CatalogClockPending>()
        .is_some()
    {
        "catalog_clock_pending"
    } else if let Some(pending) =
        error.downcast_ref::<airk_supervisor::project_supervisor::ConnectionSetupPending>()
    {
        pending.code()
    } else if error.is::<airk_catalog_control::catalog_admission::CatalogAdmissionPending>() {
        airk_catalog_control::catalog_admission::CatalogAdmissionPending::CODE
    } else if let Some(code) = airk_core::group_rules::refusal_code(error) {
        code
    } else if error.is::<airk_core::scoped_reads::ScopeReadRefused>() {
        "scoped_read_unavailable"
    } else {
        fallback
    }
}

pub use airk_frontend::usage_client::administrative_read;

struct State {
    draining: std::sync::atomic::AtomicBool,
    http: std::sync::OnceLock<Arc<http::Owner>>,
    checkpoint: Arc<checkpoint::Coordinator>,
    control_root: std::path::PathBuf,
    portable_locations: Option<airk_core::install_record::Locations>,
    instance: airk_core::identity::Incarnation,
    policy: Arc<Mutex<Broker>>,
    started: Instant,
    last_client_activity: Mutex<Instant>,
    /// The saved choice, as the running service uses it.
    keep_running: Mutex<bool>,
    /// The admitted requests that only read the startup settings.
    settings_reads: std::sync::atomic::AtomicUsize,
    login_startup: Mutex<()>,
    user: String,
    executable_sha256: String,
    runtime_sha256: Option<String>,
    shutdown: Notify,
    management: crate::service_management::Management,
    supervisor: airk_supervisor::project_supervisor::Supervisor,
    sources: airk_supervisor::source_supervisor::SourceSupervisor,
    log: airk_host::service_logs::Log,
    catalog_gate: Option<airk_catalog_control::catalog_admission::NativeCatalogAdmission>,
    legacy_connections: bool,
    native_administrative: crate::native_admin_connections::NativeAdministrativePool,
    native_caller: airk_core::identity::Incarnation,
    /// The M19 record this instance accepted; advanced after the drain.
    lifecycle: Mutex<Option<airk_core::service_lifecycle::LifecycleRecord>>,
    /// This instance's in-memory windows and scope grants (W1–W4b).
    windows: Arc<Mutex<window_plane::WindowPlane>>,
    /// Sends `RevokeScope` for the selection scopes of dropped window grants
    /// (selection authority §3.3); present with the catalog gate.
    selection_control: Option<airk_supervisor::project_supervisor::CatalogControlHandle>,
    /// A1 launch codes and admin sessions (split Phase 5), in memory.
    admin: Arc<airk_https::admin_plane::AdminPlane>,
    /// U105/U106(d): open agent selection leases, in memory.
    agents: Mutex<agent_plane::AgentPlane>,
    /// Looks at registered roots, whose drives may not answer.
    root_probes: Arc<root_probes::RootProbes>,
    exclusion_probes: Arc<root_probes::RootProbes>,
    /// Looks at the registered directories for the catalog, with those probes.
    eyes: airk_store::service::registry::catalog::look::Eyes,
    /// How often agents called AIRK, for the owner.
    usage: Arc<agent_usage::Usage>,
}

/// The system clock in Unix milliseconds, as the planes read it.
fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}

/// The agent lease plane with the system clock, OS-random nonces and, with
/// a catalog gate, live registration of each lease's nonce (nested inside
/// the plane's lock, as for windows). Without a gate every lease refuses.
fn agents(
    instance: airk_core::identity::Incarnation,
    gate: Option<airk_catalog_control::catalog_admission::NativeCatalogAdmission>,
) -> agent_plane::AgentPlane {
    agent_plane::AgentPlane::new(
        instance,
        Box::new(unix_ms),
        Box::new(|| new_instance_id().expect("the OS random source is available")),
        Box::new(
            move |selection: &airk_core::scoped_reads::SelectionScopeRef| match &gate {
                Some(gate) => gate.register_selection(selection).map_err(|error| {
                    if error.is::<airk_catalog_control::catalog_admission::SelectionLeaseFull>() {
                        agent_plane::LeaseRefused::Capacity
                    } else {
                        agent_plane::LeaseRefused::Unavailable
                    }
                }),
                None => Err(agent_plane::LeaseRefused::Unavailable),
            },
        ),
    )
}

/// The window plane with the system clock (Unix milliseconds) and the OS
/// random source for window ids, 256-bit leases and
/// selection grant nonces. W4 is checked by the catalog check it shares with
/// the admin grant (`scope_grant`); the dispatch runs that check outside the
/// `windows` lock (`window_plane::grant_unlocked`), so the inline validator
/// below is reached only by a plane call that bypasses the dispatch. With a
/// catalog gate, a stored grant's nonce is registered live with it, nested
/// inside the windows lock (selection authority §3.7).
fn windows(
    instance: airk_core::identity::Incarnation,
    control: std::path::PathBuf,
    gate: Option<airk_catalog_control::catalog_admission::NativeCatalogAdmission>,
) -> window_plane::WindowPlane {
    let random = || new_instance_id().expect("the OS random source is available");
    let registrar = gate.map(|gate| -> window_plane::SelectionRegistrar {
        Box::new(
            move |selection: &airk_core::scoped_reads::SelectionScopeRef| {
                gate.register_selection(selection).map_err(|_| ())
            },
        )
    });
    window_plane::WindowPlane::new(
        instance,
        Box::new(unix_ms),
        Box::new(random),
        Box::new(move || {
            let mut bytes = [0u8; 32];
            bytes[..16].copy_from_slice(random().as_bytes());
            bytes[16..].copy_from_slice(random().as_bytes());
            airk_core::service::WindowLease::from_bytes(bytes)
        }),
        Box::new(move |selection| scope_grant::check(&control, selection, None, None)),
    )
    .with_selection_authority(Box::new(random), registrar)
}

/// Owner revocation of dropped window grants (selection authority §3.3,
/// N4): remove each nonce from the gate's live set and mark its
/// installations revoked, under the gate lock only. Returns the pairs that
/// still need a worker `RevokeScope`. Call with no owner lock held (§3.7).
fn revoke_in_gate(
    gate: Option<&airk_catalog_control::catalog_admission::NativeCatalogAdmission>,
    dropped: window_plane::Dropped,
) -> Vec<(
    airk_core::service::WorkerIdentity,
    airk_core::service::ScopedReadRef,
)> {
    revoke_nonces_in_gate(gate, dropped.into_nonces())
}

/// [`revoke_in_gate`] for nonces of any owner plane.
fn revoke_nonces_in_gate(
    gate: Option<&airk_catalog_control::catalog_admission::NativeCatalogAdmission>,
    nonces: Vec<airk_core::identity::Incarnation>,
) -> Vec<(
    airk_core::service::WorkerIdentity,
    airk_core::service::ScopedReadRef,
)> {
    match gate {
        Some(gate) if !nonces.is_empty() => gate.revoke_selection(&nonces).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// [`revoke_in_gate`], then `RevokeScope` to each affected worker on a
/// blocking thread (it waits for each acknowledgement). A revoked nonce is
/// no longer live, so its scope is unusable even before the worker answers.
fn revoke_dropped(state: &State, dropped: window_plane::Dropped) {
    revoke_scopes(state, revoke_in_gate(state.catalog_gate.as_ref(), dropped));
}

/// `RevokeScope` for each pair on a blocking thread.
fn revoke_scopes(
    state: &State,
    pairs: Vec<(
        airk_core::service::WorkerIdentity,
        airk_core::service::ScopedReadRef,
    )>,
) {
    if let (false, Some(control)) = (pairs.is_empty(), state.selection_control.clone()) {
        drop(tokio::task::spawn_blocking(move || {
            control.revoke_selection_scopes(pairs)
        }));
    }
}

/// The A2 grants' side of the scoped-read admission gate (selection
/// authority §3.1, §3.3): a stored grant's nonce is registered live (nested
/// inside the admin plane's lock), and the nonces of dropped grants are
/// revoked after that lock is released, with `RevokeScope` to each affected
/// worker on a blocking thread, as for windows.
fn admin_selection_authority(
    gate: airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    control: Option<airk_supervisor::project_supervisor::CatalogControlHandle>,
) -> airk_https::admin_plane::SelectionAuthority {
    let register = gate.clone();
    airk_https::admin_plane::SelectionAuthority {
        register: Arc::new(
            move |selection: &airk_core::scoped_reads::SelectionScopeRef| {
                register.register_selection(selection).is_ok()
            },
        ),
        revoke: Arc::new(move |nonces: Vec<airk_core::identity::Incarnation>| {
            let pairs = gate.revoke_selection(&nonces).unwrap_or_default();
            if let (false, Some(control)) = (pairs.is_empty(), control.clone())
                && let Ok(runtime) = tokio::runtime::Handle::try_current()
            {
                drop(runtime.spawn_blocking(move || control.revoke_selection_scopes(pairs)));
            }
        }),
    }
}

/// The W4 catalog check off the async workers.
async fn blocking_scope_check(
    control: std::path::PathBuf,
    selection: airk_core::service::WindowScopeSelection,
    context: Option<&airk_mcp::read_attempt::ReadAttemptContext>,
) -> window_plane::CheckResult {
    let unavailable = || Err(scope_grant::SCOPE_UNAVAILABLE.to_owned());
    let deadline = context.map(|context| context.deadline());
    if context.is_some_and(|context| context.cancellation().is_cancelled())
        || deadline.is_some_and(|deadline| Instant::now() >= deadline)
    {
        return unavailable();
    }
    let cancel = airk_store::service::registry::SavedReadCancel::default();
    let flag = cancel.flag();
    let task = tokio::task::spawn_blocking(move || {
        scope_grant::check(&control, &selection, deadline, Some(flag))
    });
    match context {
        Some(context) => tokio::select! {
            biased;
            _ = context.cancellation().cancelled() => unavailable(),
            _ = tokio::time::sleep_until(context.deadline().into()) => unavailable(),
            result = task => result.unwrap_or_else(|_| unavailable()),
        },
        None => task.await.unwrap_or_else(|_| unavailable()),
    }
}

/// The admin plane's status read of one index, in process.
fn admin_selection_reader(
    state: Arc<std::sync::OnceLock<std::sync::Weak<State>>>,
) -> airk_https::admin_plane::SelectionReader {
    Arc::new(move |read: airk_https::admin_plane::SelectedRead| {
        let state = state.clone();
        Box::pin(async move {
            let Some(state) = state.get().and_then(std::sync::Weak::upgrade) else {
                return ControlResponse::Failure {
                    code: "service_draining".into(),
                };
            };
            if let Err(error) = tools_call::require_live(&read.context) {
                return tools_call::failed(&error);
            }
            let grant = tools_call::SelectionGrant {
                selection: read.selection,
                selection_ref: read.selection_ref,
            };
            match tools_call::admin_index_status(&state, &grant, read.context).await {
                Ok(result) => ControlResponse::ToolResult { result },
                Err(error) => error.into_response(),
            }
        })
    })
}

/// The admin plane's catalog check: the shared `scope_grant` check, off the
/// async workers.
fn admin_scope_check(control: std::path::PathBuf) -> airk_https::admin_plane::ScopeCheck {
    Arc::new(move |selection, context| {
        let control = control.clone();
        Box::pin(async move { blocking_scope_check(control, selection, context.as_ref()).await })
    })
}

fn native_admin_rebind_diagnostic(phase: &'static str, error: &anyhow::Error) {
    if cfg!(debug_assertions) && std::env::var_os("AIRK_PROCESS_DIAGNOSTICS").is_some() {
        use airk_catalog_control::{
            catalog_admission::CatalogAdmissionPending, catalog_coordinator::CatalogRevisionChanged,
        };
        let reason = if error.is::<CatalogAdmissionPending>() {
            "catalog_admission_pending"
        } else if error.is::<CatalogRevisionChanged>() {
            "catalog_revision_changed"
        } else if error.is::<airk_core::scoped_reads::ScopeReadRefused>() {
            "scope_read_refused"
        } else {
            match error
                .downcast_ref::<std::io::Error>()
                .map(std::io::Error::kind)
            {
                Some(std::io::ErrorKind::TimedOut) => "io_timeout",
                Some(std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe) => {
                    "io_closed"
                }
                _ => "other",
            }
        };
        let boundary = error
            .downcast_ref::<crate::native_admin_connections::ReadBoundary>()
            .map_or("none", |boundary| boundary.0);
        eprintln!("airk-native-admin: phase={phase} boundary={boundary} reason={reason}");
    }
}

/// Only failures before protected bytes may return to the ordinary failure
/// writer. Closing the caller's pipe drops preparation, while a read that
/// already owns its worker connection settles before delivery checks the gate.
async fn deliver_native_read<S, T, P, F>(
    stream: &mut S,
    gate: &airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    prepare: P,
    produce: impl FnOnce(T) -> F,
) -> Result<Option<ControlResponse>>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    P: std::future::Future<Output = Result<T>>,
    F: std::future::Future<Output = Result<serde_json::Value>>,
{
    use tokio::io::AsyncReadExt as _;

    let unavailable = || {
        Some(ControlResponse::Failure {
            code: "native_administrative_connection_rebind".into(),
        })
    };
    let issue = gate
        .catalog_clock()
        .context("native administrative clock unavailable")
        .and_then(|clock| gate.begin_issue(clock.namespace, clock.revision));
    let ticket = match issue {
        Ok(ticket) => ticket,
        Err(error) => {
            native_admin_rebind_diagnostic("admission", &error);
            return Ok(unavailable());
        }
    };
    let mut unexpected = [0; 1];
    let prepared = tokio::select! {
        biased;
        _ = stream.read(&mut unexpected) => return Ok(None),
        prepared = prepare => prepared,
    };
    let result = match async { produce(prepared?).await }.await {
        Ok(result) => result,
        Err(error) if error.is::<UnregisteredAdministrativeBinding>() => {
            return Ok(Some(ControlResponse::Failure {
                code: "scoped_read_unavailable".into(),
            }));
        }
        Err(error) => {
            native_admin_rebind_diagnostic("producer", &error);
            return Ok(unavailable());
        }
    };
    // A completed worker reply may be retained here while a policy fence
    // begins. Each resumed write rechecks the original admission clock.
    gate.deliver_issue(
        ticket,
        stream,
        &ControlResponse::NativeRead { result },
        Duration::from_secs(5),
    )
    .await?;
    Ok(None)
}

pub(crate) async fn native_administrative_read<S>(
    stream: &mut S,
    pool: &crate::native_admin_connections::NativeAdministrativePool,
    management: &crate::service_management::Management,
    gate: &airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    caller: Incarnation,
    method: ControlMethod,
) -> Result<Option<ControlResponse>>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    // Use half the response budget for admission, leaving the rest for the
    // worker attach, read, and reply.
    let deadline = Instant::now() + crate::ipc::control::response_budget(&method) / 2;
    let ControlMethod::NativeRead {
        project,
        request,
        usage_client,
    } = method
    else {
        anyhow::bail!("expected native administrative read");
    };
    deliver_native_read(
        stream,
        gate,
        pool.prepare(management, gate, caller, project, usage_client, deadline),
        |prepared| prepared.read(request),
    )
    .await
}

/// Drives one read and cancels it when its caller closes the connection. A
/// caller sends one request and then only reads, so anything that ends this
/// read of the stream means nobody waits for the reply. The work still runs to
/// its own end, which releases its guards in order.
async fn until_closed<S, T>(
    stream: &mut S,
    cancel: impl FnOnce(),
    work: impl std::future::Future<Output = T>,
) -> T
where
    S: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::AsyncReadExt as _;
    tokio::pin!(work);
    let mut unexpected = [0; 1];
    tokio::select! {
        biased;
        finished = &mut work => return finished,
        _ = stream.read(&mut unexpected) => cancel(),
    }
    work.await
}

async fn connection(mut stream: Stream, state: Arc<State>) -> Result<()> {
    let Some((request, length)): Option<(ControlRequest, usize)> = local_ipc::read_message_sized(
        &mut stream,
        Duration::from_secs(5),
        airk_core::service::MAX_CONTROL_REQUEST_BYTES,
    )
    .await?
    else {
        return Ok(());
    };
    // Each method keeps its own request budget (contracts §2.8); a larger
    // frame is dropped unanswered, as an oversize frame always was.
    anyhow::ensure!(
        length <= request.method.request_frame_budget(),
        "invalid native frame length"
    );
    let instance_matches = request
        .expected_instance
        .is_none_or(|expected| expected == state.instance);
    let mut delivery_context = if request.protocol == PROTOCOL_VERSION && instance_matches {
        let minted = match &request.method {
            ControlMethod::IndexStatus { read_attempt, .. } => Some(tools_call::read_context(
                airk_core::read_attempt::INDEX_STATUS_OPERATION,
                *read_attempt,
            )),
            ControlMethod::LocationTree { request } => Some(location_tree::read_context(request)),
            ControlMethod::AgentTool {
                name, read_attempt, ..
            } => match evidence_read::agent::read_context(name, *read_attempt) {
                Ok(context) => Some(Ok(context)),
                Err(error) => {
                    let result = evidence_read::agent::refused(*error);
                    return local_ipc::write_message_limited(
                        &mut stream,
                        &ControlResponse::ToolResult { result },
                        Duration::from_secs(5),
                        request.method.response_frame_budget(),
                    )
                    .await;
                }
            },
            ControlMethod::EvidenceRead { request: read } => {
                match evidence_read::native_read_context(
                    read,
                    state.catalog_gate.as_ref(),
                    state.supervisor.read_settlement_requester(),
                ) {
                    Ok(context) => Some(Ok(context)),
                    // The typed refusal of section 5, never the legacy tool form.
                    Err(error) => {
                        return local_ipc::write_message_limited(
                            &mut stream,
                            &ControlResponse::EvidenceReadFailed { error },
                            Duration::from_secs(5),
                            request.method.response_frame_budget(),
                        )
                        .await;
                    }
                }
            }
            _ => None,
        };
        match minted {
            None => None,
            Some(Ok(context)) => {
                Some(context.with_delivery_guard_factory(read_delivery::factory(&state)))
            }
            Some(Err(error)) => {
                return local_ipc::write_message_limited(
                    &mut stream,
                    &tools_call::failed(&error),
                    Duration::from_secs(5),
                    request.method.response_frame_budget(),
                )
                .await;
            }
        }
    } else {
        None
    };
    let reply_form = policy_writer::Form::of_method(&request.method);
    let admin_delivery = match &request.method {
        ControlMethod::AdminNativeCall {
            session,
            request_id,
            ..
        }
        | ControlMethod::AdminNativeRead {
            session,
            request_id,
            ..
        } => Some((session.clone(), *request_id)),
        _ => None,
    };
    if request.protocol == PROTOCOL_VERSION
        && instance_matches
        && !keep_running::is_question(&request.method)
        && let Ok(mut activity) = state.last_client_activity.lock()
    {
        *activity = Instant::now();
    }
    let mut shutdown = request.protocol == PROTOCOL_VERSION
        && instance_matches
        && matches!(request.method, ControlMethod::Shutdown);
    let response_budget = request.method.response_frame_budget();
    let _checkpoint_admission = if request.protocol == PROTOCOL_VERSION
        && instance_matches
        && native_admin::checkpoint_required(&state, &request.method)?
    {
        match state.checkpoint.admit() {
            Ok(guard) => Some(guard),
            Err(_) => {
                local_ipc::write_message(
                    &mut stream,
                    &ControlResponse::Failure {
                        code: "runtime_upgrade_in_progress".into(),
                    },
                    Duration::from_secs(5),
                )
                .await?;
                return Ok(());
            }
        }
    } else {
        None
    };
    let _settings_read = _checkpoint_admission
        .as_ref()
        .and_then(|_| keep_running::SettingsRead::of(&state, &request.method));
    let response = if request.protocol != PROTOCOL_VERSION {
        ControlResponse::Incompatible {
            protocol: PROTOCOL_VERSION,
        }
    } else if !instance_matches {
        ControlResponse::Failure {
            code: "service_instance_changed".into(),
        }
    } else {
        match request.method {
            ControlMethod::NativeRead { .. }
                if state.catalog_gate.is_none() && state.legacy_connections =>
            {
                ControlResponse::Failure {
                    code: "native_administrative_legacy".into(),
                }
            }
            method @ ControlMethod::NativeRead { .. } => match state.catalog_gate.as_ref() {
                Some(gate) => {
                    match native_administrative_read(
                        &mut stream,
                        &state.native_administrative,
                        &state.management,
                        gate,
                        state.native_caller,
                        method,
                    )
                    .await?
                    {
                        None => return Ok(()),
                        Some(failure) => failure,
                    }
                }
                None => ControlResponse::Failure {
                    code: "native_administrative_admission_unavailable".into(),
                },
            },
            ControlMethod::Connect { project } => {
                if state.catalog_gate.is_some() {
                    // A per-project connection under an active catalog relied on
                    // an imported reviewed grant; reviewed grants were removed
                    // (change-log entry 68 part 3), so it reads through an open
                    // agent read or a window selection instead.
                    ControlResponse::Failure {
                        code: "scoped_read_unavailable".into(),
                    }
                } else if state.legacy_connections {
                    state.supervisor.connect(project).await
                } else {
                    ControlResponse::Failure {
                        code: "catalog_admission_unavailable".into(),
                    }
                }
            }
            ControlMethod::AgentSettingsApplyOwner { request } => {
                agent_settings::apply(&request, true)
            }
            method => {
                let watched = matches!(
                    method,
                    ControlMethod::EvidenceRead { .. }
                        | ControlMethod::AgentTool { .. }
                        | ControlMethod::LocationTree { .. }
                )
                .then_some(())
                .and(delivery_context.as_ref())
                .map(|context| context.cancellation().clone());
                let work = canonical_control(state.clone(), method, None, delivery_context.clone());
                let (response, requested_shutdown) = match watched {
                    Some(cancellation) => {
                        until_closed(&mut stream, || cancellation.cancel(), work).await?
                    }
                    None => work.await?,
                };
                shutdown |= requested_shutdown;
                response
            }
        }
    };
    let mut response = response;
    if let ControlResponse::AdminNativeChunk { .. } = &response
        && let Some((session, id)) = admin_delivery
    {
        match state.admin.native_delivery(&session, id) {
            Ok(context) => {
                #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                let _ = evidence_read::delivery_gate::hold(
                    evidence_read::delivery_gate::Step::Chunk,
                    &context,
                )
                .await;
                delivery_context = Some(context);
            }
            // The session of this reply ended, so the reply stays here and the
            // caller is told why. A connection that only closes looks like a
            // lost answer, and the caller would keep the ended session.
            Err(_) if state.admin.native_ended(&session) => {
                response = ControlResponse::Failure {
                    code: "admin_session_invalid".into(),
                };
            }
            Err(error) => return Err(error),
        }
    }
    if let ControlResponse::Failure { code, .. }
    | ControlResponse::CatalogOutcomeUnknown { code, .. }
    | ControlResponse::CatalogIndexNameConflict { code, .. }
    | ControlResponse::SourceChangeBusy { code, .. } = &response
    {
        state.log.record_code(
            airk_core::service_logs::LogKind::ControlFailed,
            None,
            None,
            Some(code),
        );
    } else if matches!(response, ControlResponse::Incompatible { .. }) {
        state.log.record_code(
            airk_core::service_logs::LogKind::ControlFailed,
            None,
            None,
            Some("runtime_incompatible"),
        );
    }
    deliver_control_response(&state.shutdown, shutdown, async {
        if let Some(context) = &delivery_context {
            policy_writer::write_response(
                &mut stream,
                context,
                reply_form,
                &response,
                response_budget,
            )
            .await
        } else {
            local_ipc::write_message_limited(
                &mut stream,
                &response,
                Duration::from_secs(5),
                response_budget,
            )
            .await
        }
    })
    .await
}

fn portable_data_root(locations: &airk_core::install_record::Locations, path: &Path) -> bool {
    let normalize = airk_process::user_folders::canonical_location;
    path.is_absolute()
        && normalize(Path::new(&locations.data))
            .is_ok_and(|root| normalize(path).is_ok_and(|path| path.starts_with(root)))
}

/// Canonical control behavior shared by the authenticated pipe and native Admin.
/// Boxed at this boundary so the private facade cannot form an async type cycle.
type ControlFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<(ControlResponse, bool)>> + Send>>;

/// The future of one operation, on the heap. It is built in the frame of this
/// function, which ends before the future runs. Built where it is awaited, an
/// unoptimized build keeps copies of it in the frame of the dispatcher, and the
/// frames of every other operation then lie on top of them.
#[inline(never)]
fn on_heap<'a, T, F>(
    make: impl FnOnce() -> F,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>
where
    F: std::future::Future<Output = T> + Send + 'a,
{
    Box::pin(make())
}

fn canonical_control(
    state: Arc<State>,
    method: ControlMethod,
    effect_check: Option<airk_https::admin_plane::NativeDispatchCheck>,
    captured_context: Option<airk_mcp::read_attempt::ReadAttemptContext>,
) -> ControlFuture {
    Box::pin(async move {
        if let Some(check) = &effect_check
            && let Err(code) = check()
        {
            return Ok((ControlResponse::Failure { code: code.into() }, false));
        }
        if let Some(locations) = &state.portable_locations {
            let data_root = match &method {
                ControlMethod::CatalogIndexSetupDraft { selection } => Some(&selection.data_root),
                ControlMethod::CatalogIndexMoveDraft { selection } => Some(&selection.data_root),
                ControlMethod::CatalogIndexSetupMeasure { draft }
                | ControlMethod::CatalogIndexSetupApply { draft } => {
                    Some(&draft.request.registration.data_root)
                }
                _ => None,
            };
            if data_root
                .is_some_and(|data_root| !portable_data_root(locations, Path::new(data_root)))
            {
                return Ok((
                    ControlResponse::Failure {
                        code: "data_root_scope_conflict".into(),
                    },
                    false,
                ));
            }
        }
        let mut shutdown = matches!(method, ControlMethod::Shutdown);
        let response = match method {
            method @ (ControlMethod::AdminNativeOpen { .. }
            | ControlMethod::AdminNativeCall { .. }
            | ControlMethod::AdminNativeRead { .. }
            | ControlMethod::AdminNativeCancel { .. }
            | ControlMethod::AdminNativeClose { .. }) => {
                native_admin::response(state.clone(), method).await
            }
            ControlMethod::ScopedLogs { request } => {
                if effect_check.is_some() {
                    ControlResponse::Failure {
                        code: "admin_scope_not_granted".into(),
                    }
                } else {
                    scoped_logs::read(state.control_root.clone(), request).await
                }
            }
            ControlMethod::HttpEndpoint => ControlResponse::HttpEndpoint {
                endpoint: state
                    .http
                    .get()
                    .map(|owner| owner.descriptor().map(Box::new))
                    .transpose()?,
            },
            ControlMethod::UpgradeRecoveryProbe { operation_id } => {
                state.checkpoint.validate_recovery(&state, operation_id)?
            }
            ControlMethod::ReleaseUpgradeAdmission { operation_id } => {
                state
                    .checkpoint
                    .release(state.clone(), operation_id)
                    .await?;
                ControlResponse::UpgradeAdmissionReleased { operation_id }
            }
            ControlMethod::PrepareUpgradeCheckpoint {
                operation_id,
                candidate_execution_sha256,
            } => {
                state
                    .checkpoint
                    .prepare(state.clone(), operation_id, candidate_execution_sha256)
                    .await?;
                if let Some(owner) = state.http.get() {
                    owner.update_state()?;
                }
                ControlResponse::UpgradeCheckpoint {
                    observation: Box::new(state.checkpoint.prepared(&state, operation_id)?),
                }
            }
            ControlMethod::ObserveUpgradeCheckpoint { operation_id } => {
                ControlResponse::UpgradeCheckpoint {
                    observation: Box::new(state.checkpoint.observe(&state, operation_id).await?),
                }
            }
            ControlMethod::Health => {
                let now = Instant::now();
                let policy = state
                    .policy
                    .lock()
                    .map_err(|_| anyhow::anyhow!("service policy unavailable"))?
                    .status(now);
                ControlResponse::Health {
                    observation: Box::new(ServiceHealth {
                        catalog_clock: state
                            .catalog_gate
                            .as_ref()
                            .and_then(|gate| gate.catalog_clock()),
                        storage_formats: Some(airk_core::storage_format::CURRENT),
                        build: airk_supervisor::runtime_metadata::process().build,
                        build_error: airk_supervisor::runtime_metadata::process().metadata_error,
                        logs: state.log.telemetry(),
                        previous_exit: state.log.previous_exit(),
                        version: env!("CARGO_PKG_VERSION").into(),
                        protocol: PROTOCOL_VERSION,
                        instance: policy.service,
                        process_id: std::process::id(),
                        executable_sha256: state.executable_sha256.clone(),
                        runtime_sha256: state.runtime_sha256.clone(),
                        user: state.user.clone(),
                        uptime_ms: state.started.elapsed().as_millis().min(u64::MAX as u128) as u64,
                        policy,
                    }),
                }
            }
            ControlMethod::Shutdown => ControlResponse::Stopping,
            ControlMethod::NativeRead { .. } | ControlMethod::Connect { .. } => {
                ControlResponse::Failure {
                    code: "native_pipe_delivery_required".into(),
                }
            }
            ControlMethod::Workers { projects } => state.supervisor.workers_status(&projects),
            ControlMethod::Worker { project } => state.supervisor.worker_status(project),
            ControlMethod::RestartProject { project, expected } => {
                state.supervisor.restart_project(project, expected).await
            }
            ControlMethod::SourceStatus => state.sources.status(),
            ControlMethod::Resources => state.supervisor.resource_status(),
            ControlMethod::ConfigureResources { configuration } => {
                state
                    .supervisor
                    .update_resources(
                        airk_supervisor::project_supervisor::ResourceUpdate::Replace(configuration),
                    )
                    .await
            }
            ControlMethod::ClientRequestPrepare {
                caller,
                key,
                request,
            } => journal::prepare(&state.control_root, caller, key, *request),
            ControlMethod::ClientRequestList {} => journal::list(&state.control_root),
            ControlMethod::ClientRequestSubmit { nonce } => {
                journal::submit(&state.control_root, nonce).await
            }
            ControlMethod::ClientRequestForget { nonce } => {
                journal::forget(&state.control_root, nonce)
            }
            ControlMethod::PlanRegistration {
                root,
                data_root,
                collection,
                storage,
            } => registration::plan(&root, &data_root, &collection, storage),
            // W4 (U77, selection authority S1b): the catalog check runs with
            // the windows lock released; the stored grant's nonce is
            // registered live, and every dropped nonce is revoked after the
            // lock is released (§3.7).
            ControlMethod::WindowScopeGrant {
                window_id,
                lease,
                selection,
            } => {
                let control = state.control_root.clone();
                let (response, dropped) = window_plane::grant_unlocked(
                    &state.windows,
                    &window_id,
                    &lease,
                    &selection,
                    |selection| blocking_scope_check(control, selection, captured_context.as_ref()),
                )
                .await;
                revoke_dropped(&state, dropped);
                response
            }
            // A2 belongs to an admin session, which the pipe never has; the
            // admin plane serves it without this endpoint.
            // W1-W3 and W4b (split step 3f.2): in memory.
            method @ (ControlMethod::WindowOpen { .. }
            | ControlMethod::WindowRenew { .. }
            | ControlMethod::WindowClose { .. }
            | ControlMethod::WindowScopeRelease { .. }) => {
                let dispatched = match state.windows.lock() {
                    Ok(mut windows) => windows.dispatch_reporting(&method, |class| {
                        state.log.record_code(
                            airk_core::service_logs::LogKind::ConnectionFailed,
                            None,
                            None,
                            Some(class.log_code()),
                        );
                    }),
                    Err(_) => None,
                };
                match dispatched {
                    Some((response, dropped)) => {
                        revoke_dropped(&state, dropped);
                        response
                    }
                    None => ControlResponse::Failure {
                        code: "window_plane_unavailable".into(),
                    },
                }
            }
            ControlMethod::PrepareConfiguration { project, draft } => {
                configuration::prepare(&state.control_root, project, draft).await
            }
            ControlMethod::PrepareStorage { project } => {
                registration::prepare_storage(&state.control_root, project)
            }
            ControlMethod::ResolveProject { target } => {
                resolve::response(&state.control_root, target).await
            }
            ControlMethod::RecordClientError { operation, input } => {
                match airk_host::service_logs::record_client_error(
                    &state.control_root,
                    &operation,
                    input.as_bytes(),
                ) {
                    Ok(()) => ControlResponse::ClientErrorRecorded {},
                    Err(_) => ControlResponse::Failure {
                        code: "invalid_client_error".into(),
                    },
                }
            }
            ControlMethod::AgentEndpoint {} => agents::endpoint(&state.control_root).await,
            ControlMethod::WorkspaceScopeDefault(request) => {
                open_reads::set_workspace_default(&state, request).await
            }
            ControlMethod::WorkspaceScopeDefaults {} => {
                open_reads::workspace_defaults_response(&state).await
            }
            // M22/M23 (U100) and M21 (U101): file system and OS work off the
            // async workers; a failure carries its leading code.
            ControlMethod::StorageInventory {} => {
                let control = state.control_root.clone();
                let portable = state.portable_locations.clone();
                let answer = tokio::task::spawn_blocking(move || {
                    native_admin::check_effect(effect_check.as_ref())?;
                    storage::inventory(storage::served_locations(&control, portable)?.paths())
                })
                .await;
                match answer {
                    Ok(Ok(inventory)) => ControlResponse::StorageInventory { inventory },
                    Ok(Err(error)) => ControlResponse::Failure {
                        code: storage::failure_code(&error, "storage_unavailable"),
                    },
                    Err(_) => ControlResponse::Failure {
                        code: "storage_unavailable".into(),
                    },
                }
            }
            ControlMethod::StoragePurgePlan { kind } => {
                let (control, log) = (state.control_root.clone(), state.log.clone());
                let portable = state.portable_locations.clone();
                let answer = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
                    native_admin::check_effect(effect_check.as_ref())?;
                    let plan = storage::purge_plan(
                        kind,
                        &storage::served_locations(&control, portable)?,
                        &log,
                    )?;
                    let digest = plan.digest()?;
                    Ok((plan, digest))
                })
                .await;
                match answer {
                    Ok(Ok((plan, plan_digest))) => {
                        ControlResponse::StoragePurgePlan { plan, plan_digest }
                    }
                    Ok(Err(error)) => ControlResponse::Failure {
                        code: storage::failure_code(&error, "storage_unavailable"),
                    },
                    Err(_) => ControlResponse::Failure {
                        code: "storage_unavailable".into(),
                    },
                }
            }
            ControlMethod::StoragePurge { kind, plan_digest } => {
                let (control, log) = (state.control_root.clone(), state.log.clone());
                let portable = state.portable_locations.clone();
                let answer = tokio::task::spawn_blocking(move || {
                    native_admin::check_effect(effect_check.as_ref())?;
                    storage::purge(
                        kind,
                        plan_digest,
                        &storage::served_locations(&control, portable)?,
                        &log,
                    )
                })
                .await;
                match answer {
                    Ok(Ok(receipt)) => ControlResponse::StoragePurged { receipt },
                    Ok(Err(error)) => ControlResponse::Failure {
                        code: storage::failure_code(&error, "storage_unavailable"),
                    },
                    Err(_) => ControlResponse::Failure {
                        code: "storage_unavailable".into(),
                    },
                }
            }
            ControlMethod::LoginStartup { action } => {
                login::answer(&state, action, None, effect_check).await
            }
            ControlMethod::StartupSettings { request } => {
                login::owner_startup(state.clone(), request, effect_check).await
            }
            ControlMethod::KeepRunning { change } => {
                keep_running::answer(&state, change, effect_check).await
            }
            // M24: folders only, off the async workers; a failure carries its
            // leading code (`folder_not_found`, `folder_link_not_followed`, …).
            ControlMethod::FolderBrowse {
                path,
                show_hidden,
                after,
            } => {
                let control = state.control_root.clone();
                let portable = state.portable_locations.clone();
                let answer = tokio::task::spawn_blocking(move || {
                    native_admin::check_effect(effect_check.as_ref())?;
                    folders::browse(
                        &control,
                        portable,
                        path.as_deref(),
                        show_hidden,
                        after.as_deref(),
                    )
                })
                .await;
                match answer {
                    Ok(Ok(listing)) => ControlResponse::FolderListing { listing },
                    Ok(Err(error)) => ControlResponse::Failure {
                        code: storage::failure_code(&error, "folder_unavailable"),
                    },
                    Err(_) => ControlResponse::Failure {
                        code: "folder_unavailable".into(),
                    },
                }
            }
            ControlMethod::AbandonLifecycle { id } => {
                match lifecycle::abandon(&state.control_root, state.instance, id) {
                    Ok(record) => ControlResponse::LifecycleAbandoned { record },
                    Err(error) => ControlResponse::Failure {
                        code: lifecycle::failure_code(&error),
                    },
                }
            }
            ControlMethod::LifecycleStatus => match lifecycle::status(&state.control_root) {
                Ok((explicitly_stopped, pending)) => ControlResponse::LifecycleStatus {
                    explicitly_stopped,
                    pending,
                },
                Err(error) => ControlResponse::Failure {
                    code: lifecycle::failure_code(&error),
                },
            },
            ControlMethod::Lifecycle {
                action,
                caller,
                key,
            } => match lifecycle::accept(
                &state.control_root,
                state.instance,
                &state.executable_sha256,
                action,
                caller,
                key,
            ) {
                Ok(record) => {
                    // A replay for an earlier instance answers its record only.
                    if record.phase == airk_core::service_lifecycle::LifecyclePhase::Draining
                        && record.request.expected_instance == state.instance
                    {
                        *state
                            .lifecycle
                            .lock()
                            .map_err(|_| anyhow::anyhow!("lifecycle state unavailable"))? =
                            Some(record.clone());
                        shutdown = true;
                    }
                    ControlResponse::LifecycleAccepted {
                        record,
                        service_instance: state.instance,
                        process_id: std::process::id(),
                    }
                }
                Err(error) => ControlResponse::Failure {
                    code: lifecycle::failure_code(&error),
                },
            },
            // Only the native pipe captures this context and delivers the page
            // under its guards. Any other caller of this function is refused.
            ControlMethod::LocationTree { request } => match captured_context {
                Some(context) => {
                    on_heap(|| location_tree::response(&state, *request, context)).await
                }
                None => ControlResponse::Failure {
                    code: scope_grant::SCOPE_UNAVAILABLE.into(),
                },
            },
            // The protected pipe reads as the owner. Only it captures the
            // context, and delivers the reply under its guards.
            ControlMethod::EvidenceRead { request } => match captured_context {
                Some(context) => {
                    on_heap(|| {
                        evidence_read::response(
                            &state,
                            *request,
                            context,
                            airk_core::read_scope::ReadAudience::Owner,
                        )
                    })
                    .await
                }
                None => ControlResponse::EvidenceReadFailed {
                    error: Box::new(
                        airk_core::evidence_read::EvidenceRefused::ScopedReadUnavailable.error(),
                    ),
                },
            },
            ControlMethod::IndexStatus { project, .. } => match captured_context {
                Some(context) => {
                    on_heap(|| tools_call::index_status(&state, project, context)).await
                }
                None => ControlResponse::Failure {
                    code: scope_grant::SCOPE_UNAVAILABLE.into(),
                },
            },
            // The same entry as the loopback agent routes. Only the native pipe
            // captures the context and delivers the reply under its guards.
            ControlMethod::AgentTool {
                name,
                arguments,
                scope,
                workspace,
                usage_client,
                read_attempt: _,
            } => ControlResponse::ToolResult {
                result: match captured_context {
                    Some(context) => {
                        let call = evidence_read::agent::AgentCall {
                            tool: name,
                            arguments,
                            selection: airk_mcp::read_attempt::AgentSelection {
                                scope,
                                workspaces: workspace.into_iter().collect(),
                            },
                            client: usage_client,
                        };
                        on_heap(|| evidence_read::agent::answer(&state, call, context)).await
                    }
                    None => evidence_read::agent::refused(
                        airk_core::evidence_read::EvidenceRefused::ScopedReadUnavailable.error(),
                    ),
                },
            },
            ControlMethod::AgentSettings { section } => agent_settings::read(&section),
            ControlMethod::AgentSettingsApply { request } => agent_settings::apply(&request, false),
            ControlMethod::AgentSettingsApplyOwner { .. } => ControlResponse::Failure {
                code: "settings_owner_required".into(),
            },
            ControlMethod::CatalogMissingExclusions { request } => {
                missing_exclusions::read(&state, request).await
            }
            ControlMethod::CatalogPage { request }
                if request.kind == airk_core::catalog_management::CatalogKind::Memberships
                    && request.project_id.is_some()
                    && request.after.is_none() =>
            {
                let started = Instant::now();
                let mut look = None;
                let response = state
                    .management
                    .request_guarded_with_look(
                        ControlMethod::CatalogPage {
                            request: request.clone(),
                        },
                        effect_check,
                        Some(&mut look),
                    )
                    .await;
                missing_exclusions::attach_group(&state, request, look, started, response).await
            }
            ControlMethod::CatalogIndexSetupMeasure { draft } => {
                let request = draft.request.clone();
                let method = ControlMethod::CatalogIndexSetupMeasure { draft };
                let response = agent_usage::management_reply(&state.usage, method, |request| {
                    state.management.request_guarded(request, effect_check)
                })
                .await;
                setup_preview::measure(response, request).await
            }
            ControlMethod::CatalogPolicyMeasure {
                request,
                preview_digest,
            } => {
                let policy = setup_preview::reviewed_policy(&request);
                let method = ControlMethod::CatalogPolicyMeasure {
                    request,
                    preview_digest,
                };
                let response = agent_usage::management_reply(&state.usage, method, |request| {
                    state.management.request_guarded(request, effect_check)
                })
                .await;
                setup_preview::measure_policy(
                    response,
                    policy,
                    state.control_root.clone(),
                    |method| state.management.request(method),
                )
                .await
            }
            method => {
                let response = agent_usage::management_reply(&state.usage, method, |request| {
                    state.management.request_guarded(request, effect_check)
                })
                .await;
                setup_preview::attach(response).await
            }
        };
        if shutdown {
            state
                .draining
                .store(true, std::sync::atomic::Ordering::Release);
        }
        Ok((response, shutdown))
    })
}

#[cfg(test)]
pub(crate) fn usage_retirement_for_test(
    root: std::path::PathBuf,
    log: airk_host::service_logs::Log,
) -> impl Fn(airk_core::index_catalog::IndexId) + Send + Sync {
    agent_usage::retirement_hook(Arc::new(agent_usage::Usage::new(root, log)))
}

/// Accepted shutdown belongs to the service, independently of reply delivery.
async fn deliver_control_response(
    shutdown: &Notify,
    requested_shutdown: bool,
    write: impl std::future::Future<Output = Result<()>>,
) -> Result<()> {
    if requested_shutdown {
        shutdown.notify_one();
    }
    write.await
}

/// The admin plane's calls reach this instance's own control endpoint, so
/// they run the same canonical handlers as every pipe client.
fn admin_dispatch(
    control: std::path::PathBuf,
    instance: airk_core::identity::Incarnation,
) -> airk_https::admin_plane::Dispatch {
    Arc::new(move |method: ControlMethod| {
        let control = control.clone();
        Box::pin(async move {
            if matches!(
                &method,
                ControlMethod::AgentSettingsApplyOwner { .. }
                    | ControlMethod::AgentSettingsApply { .. }
            ) {
                return Ok(ControlResponse::Failure {
                    code: "owner_control_required".into(),
                });
            }
            request_for_instance(&control, method, instance).await
        })
    })
}

pub async fn serve(root: &Path) -> Result<()> {
    serve_foreground(root, None).await
}

/// Serve as an admitted private role (split step 3b.1e-2): once this instance
/// holds the single-instance lease, a predecessor's pending lifecycle record
/// is completed and an explicit start clears the saved Stop.
pub async fn serve_admitted(root: &Path, mode: airk_core::install_record::StartMode) -> Result<()> {
    serve_with_admission(
        root,
        keep_running::IDLE_LIMIT,
        Some(mode),
        ServiceSource::Standard,
    )
    .await
}

/// The package verifies its own executable and private layout before
/// requesting the same first-start, lifecycle and catalog admission.
pub async fn serve_portable(
    package: &airk_ipc::portable::Package,
    mode: airk_core::install_record::StartMode,
) -> Result<()> {
    airk_ipc::portable::require_managed_service_stopped().await?;
    serve_with_admission(
        &package.control(),
        keep_running::IDLE_LIMIT,
        Some(mode),
        ServiceSource::Portable(package),
    )
    .await
}

/// A scheduled login uses automatic admission, including the saved Stop.
pub(crate) async fn serve_login_admitted(root: &Path) -> Result<()> {
    let result = serve_admitted(root, airk_core::install_record::StartMode::Automatic).await;
    login_start_result(result)
}

fn login_start_result(result: Result<()>) -> Result<()> {
    match result {
        Err(error)
            if error.is::<ServiceAlreadyRunning>()
                || error.is::<lifecycle::ServiceExplicitlyStopped>() =>
        {
            Ok(())
        }
        result => result,
    }
}

#[derive(Debug)]
struct ServiceAlreadyRunning;

impl std::fmt::Display for ServiceAlreadyRunning {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(
            "service_already_running: another AIRK service owns this control directory; use the running service (`airk service status`) instead of starting a second one",
        )
    }
}

/// Exactly one service owns a control root. While a live service holds the
/// single-instance lease, a second `serve`, `managed-serve`, `foreground` or
/// `host` start is refused with the typed `service_already_running` code; the
/// lease and its exclusion are unchanged.
fn acquire_single_instance(root: &Path) -> Result<airk_store::service::ServiceLease> {
    airk_store::service::ServiceLease::acquire(root).map_err(|error| {
        let held = error.chain().any(|cause| {
            matches!(
                cause.downcast_ref::<std::fs::TryLockError>(),
                Some(std::fs::TryLockError::WouldBlock)
            )
        });
        if held {
            error.context(ServiceAlreadyRunning)
        } else {
            error
        }
    })
}

/// Admit an explicitly bound disposable runtime before a private child role can
/// look up any installation metadata.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn admit_required_runtime_fixture(control: &Path) -> Result<()> {
    use airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV;

    let root = std::env::var_os(RUNTIME_FIXTURE_ROOT_ENV)
        .context("role_admission_refused: private runtime fixture root is required")?;
    i4_fixture::admit_runtime(Path::new(&root), control)
        .context("role_admission_refused: private runtime fixture root is invalid")
}

/// `idle_limit` replaces the idle time after which a service that need not
/// keep running ends.
pub async fn serve_foreground(root: &Path, idle_limit: Option<Duration>) -> Result<()> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if airk_process::user_folders::i4_fixture_root().is_none()
        && let Some(fixture) =
            std::env::var_os(airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV)
    {
        i4_fixture::admit_runtime(Path::new(&fixture), root)?;
    }
    serve_with_admission(
        root,
        idle_limit.unwrap_or(keep_running::IDLE_LIMIT),
        None,
        ServiceSource::Standard,
    )
    .await
}

/// Run the regular foreground service with its disposable I4 record pinned.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub async fn serve_i4_fixture(
    control: &Path,
    root: &Path,
    idle_limit: Option<Duration>,
) -> Result<()> {
    let _metadata = i4_fixture::admit(root, control)?;
    evidence_read::delivery_gate::enable_for_admitted_i4();
    let start = first_start::fixture_rendezvous_port()?
        .map(|_| airk_core::install_record::StartMode::Explicit);
    serve_with_admission(
        control,
        idle_limit.unwrap_or(keep_running::IDLE_LIMIT),
        start,
        ServiceSource::I4ForegroundFixture,
    )
    .await
}

#[derive(Clone, Copy)]
enum ServiceSource<'a> {
    Standard,
    Portable(&'a airk_ipc::portable::Package),
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    I4ForegroundFixture,
}

async fn serve_with_admission(
    root: &Path,
    idle_limit: Duration,
    admission: Option<airk_core::install_record::StartMode>,
    source: ServiceSource<'_>,
) -> Result<()> {
    let mut admission = admission;
    loop {
        match serve_once(root, idle_limit, admission, source).await {
            Err(error) if error.is::<checkpoint::LeaseExpired>() => {
                admission = admission.map(|_| airk_core::install_record::StartMode::Automatic);
            }
            result => return result,
        }
    }
}

async fn serve_once(
    root: &Path,
    idle_limit: Duration,
    admission: Option<airk_core::install_record::StartMode>,
    source: ServiceSource<'_>,
) -> Result<()> {
    let started = Instant::now();
    let (portable_locations, setup_start_guard) = match source {
        ServiceSource::Standard => (None, crate::setup_role::start_gate(root)?),
        ServiceSource::Portable(package) => {
            let locations = package.locations()?;
            airk_host::service_locations::adopt(airk_host::service_locations::installed(
                &locations,
            )?)?;
            (Some(locations), None)
        }
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        ServiceSource::I4ForegroundFixture => {
            (None, crate::setup_role::start_gate_for_i4_fixture(root)?)
        }
    };
    airk_store::service::registry::catalog::genesis::refuse_retired_upgrade(root)?;
    airk_host::install_layout::validate_control_root(root)?;
    if portable_locations.is_none() {
        airk_installer::runtime_install::require_baseline_service(root)?;
    }
    local_ipc::prepare_root(root)?;
    let lease = acquire_single_instance(root)?;
    checkpoint::recover_expired_predecessor(
        lease.root(),
        std::time::SystemTime::now(),
        airk_host::runtime_pair::current_executable_sha256,
    )?;
    let instance = new_instance_id()?;
    // A legacy control ownership receipt may need to open the registry.
    let startup =
        airk_host::service_logs::ResidentStart::prepare(lease.root().to_path_buf(), instance)
            .with_code(start_identity(source));
    airk_host::install_layout::record_control_root(&lease)?;
    if let Err(error) =
        airk_store::service::registry::ServiceRegistry::recover_wal_after_stop(&lease)
    {
        let code = error
            .downcast_ref::<airk_store::service::registry::RegistryWalRefusal>()
            .map_or("registry_wal_recovery_failed", |refusal| refusal.code());
        let _ = airk_host::service_logs::record_service_error(
            root,
            "registry_wal_startup",
            code,
            &error,
        );
        let (log, _guard) = startup.start();
        return terminal::record(&log, Err(error));
    }
    // An installed (admitted) start gives a control root without a catalog its
    // fresh Genesis first: before the lifecycle and stop checks open the
    // registry (Genesis fences ordinary admission until it settles, so an
    // interrupted one is only completed here) and before any supervisor, log
    // writer or registry actor starts. Development `serve` roots keep running
    // without one.
    let lease = if admission.is_some() {
        first_start::ensure_catalog(lease)?
    } else {
        lease
    };
    if let Some(mode) = admission {
        lifecycle::admit_start(root, mode)?;
    }
    lifecycle::require_saved_start(root)?;
    let ownership = Arc::new(lease);
    let (log, log_guard) = startup.start();
    service_startup_diagnostic(started, "service_started");
    let result = run_resident(
        idle_limit,
        &ownership,
        setup_start_guard,
        instance,
        &log,
        portable_locations,
        started,
    )
    .await;
    drop(log_guard);
    if result
        .as_ref()
        .is_err_and(|error| error.is::<checkpoint::LeaseExpired>())
    {
        return result;
    }
    terminal::record(&log, result)
}

/// Under which identity macOS runs this installed service (Decision 208).
fn start_identity(source: ServiceSource<'_>) -> Option<&'static str> {
    use airk_process::own_identity::{StartIdentity, VARIABLE};
    if !cfg!(target_os = "macos") || !matches!(source, ServiceSource::Standard) {
        return None;
    }
    let by_sign_in = crate::setup_role::started_by_login(std::env::args_os().skip(1));
    StartIdentity::observed(by_sign_in, std::env::var_os(VARIABLE).as_deref())
        .map(StartIdentity::code)
}

fn service_startup_diagnostic(started: Instant, phase: &'static str) {
    if cfg!(debug_assertions) && std::env::var_os("AIRK_PROCESS_DIAGNOSTICS").is_some() {
        eprintln!(
            "airk-service-startup: {phase} elapsed_ms={}",
            started.elapsed().as_millis()
        );
    }
}

async fn run_resident(
    idle_limit: Duration,
    ownership: &Arc<airk_store::service::ServiceLease>,
    setup_start_guard: Option<airk_ipc::private_record::PrivateLock>,
    instance: Incarnation,
    log: &airk_host::service_logs::Log,
    portable_locations: Option<airk_core::install_record::Locations>,
    started: Instant,
) -> Result<()> {
    let root = ownership.root();
    ownership
        .prepare_control_endpoint()
        .context(terminal::Failure::ControlBind)?;
    local_ipc::prepare_control_endpoint(ownership.root())
        .context(terminal::Failure::ControlBind)?;
    let mut legacy_connections = false;
    // Authenticate and record the catalog owner before supervisors can start
    // opening the registry. The metadata actor inherits this same connection.
    let catalog_at_start = match airk_store::service::registry::ServiceRegistry::open_for_service(
        ownership, instance,
    ) {
        Ok(mut registry) => {
            match registry.catalog_state()? {
                None => {
                    legacy_connections = true;
                    None
                }
                Some(catalog) => {
                    let supported = airk_store::service::registry::catalog::capabilities();
                    ensure!(
                        supported.supports(
                            catalog.schema,
                            catalog.authority_contract,
                            catalog.policy_contract
                        ),
                        "catalog_authority_contract_unsupported"
                    );
                    match catalog.authority_contract {
                        0 => {
                            ensure!(
                                catalog.policy_contract == 0,
                                "catalog_authority_contract_unsupported"
                            );
                            legacy_connections = true;
                            None
                        }
                        1 => {
                            ensure!(
                            catalog.activated && catalog.policy_contract <= airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT,
                            "catalog_authority_not_ready"
                        );
                            let damaged = registry.record_service_instance_with_audit_diagnostics(
                                ownership, instance,
                            )?;
                            for (project, detail) in damaged {
                                let _ = airk_host::service_logs::record_service_error(
                                    root,
                                    "automatic_audit_schedule_damaged",
                                    "automatic_audit_schedule_damaged",
                                    &anyhow::anyhow!(
                                        "project {project} automatic check schedule damaged: {detail}"
                                    ),
                                );
                            }
                            if let Some(installed) = airk_host::service_locations::adopted(root)? {
                                registry
                                    .record_installed_locations(ownership, installed.paths())?;
                            }
                            airk_host::install_layout::record_registry_root(
                                ownership,
                                catalog.namespace,
                            )?;
                            let gate = airk_catalog_control::catalog_admission::NativeCatalogAdmission::new(
                                instance, catalog.namespace, catalog.revision, 1,
                            )?;
                            Some((gate, registry))
                        }
                        _ => anyhow::bail!("catalog_authority_contract_unsupported"),
                    }
                }
            }
        }
        Err(error) if error.is::<airk_store::service::registry::catalog::AdmissionPending>() => {
            return Err(error);
        }
        Err(error)
            if error.is::<airk_store::service::registry::RegistryWalRefusal>()
                || error
                    .is::<airk_store::service::registry::catalog::RegistrySchemaUnsupported>() =>
        {
            return Err(error);
        }
        Err(_) => None,
    };
    let catalog_gate = catalog_at_start.as_ref().map(|(gate, _)| gate.clone());
    let policy = Arc::new(Mutex::new(Broker::new(instance, BrokerLimits::service())?));
    let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
        root.canonicalize()?,
        instance,
        log.clone(),
    )?;
    let supervisor = airk_supervisor::project_supervisor::Supervisor::start(
        root.canonicalize()?,
        instance,
        policy.clone(),
        sources.telemetry_complete.clone(),
        sources.continuity(),
        log.clone(),
        ownership.clone(),
        airk_supervisor::runtime_metadata::project_worker_hooks(),
    )?;
    let root_probes = Arc::new(root_probes::RootProbes::default());
    let eyes = root_probes::eyes(root_probes.clone());
    // The listener still waits for exact predecessor recovery through Attach
    // and for saved fence restoration by the registry actor.
    let usage = Arc::new(agent_usage::Usage::new(root.canonicalize()?, log.clone()));
    let catalog_binding = match catalog_at_start {
        Some((gate, registry)) => {
            service_startup_diagnostic(started, "catalog_attach_begin");
            let control = supervisor.catalog_control(gate.clone())?;
            service_startup_diagnostic(started, "catalog_attached");
            Some(crate::service_management::CatalogBinding {
                control,
                gate,
                registry,
                eyes: eyes.clone(),
                on_missing_retired: Some(Arc::new(agent_usage::retirement_hook(usage.clone()))),
            })
        }
        None => {
            service_startup_diagnostic(started, "legacy_catalog");
            None
        }
    };
    // The same attached port, for owner revocation of window grants.
    let selection_control = catalog_binding
        .as_ref()
        .map(|binding| binding.control.clone());
    service_startup_diagnostic(started, "metadata_ready_wait");
    let management = crate::service_management::Management::start_with_catalog(
        root.canonicalize()?,
        instance,
        sources.wake_handle(),
        log.clone(),
        ownership.clone(),
        catalog_binding,
        #[cfg(test)]
        None,
    )?;
    // Publish no control listener until native pending fences have been restored
    // by the accepted metadata owner and its strict Ready handshake completed.
    service_startup_diagnostic(started, "metadata_ready");
    sources.set_missing_reporter(management.missing_reporter())?;
    supervisor.set_oversized_reporter(management.oversized_reporter())?;
    let address = local_ipc::endpoint(root, "control")?;
    service_startup_diagnostic(started, "control_bind_begin");
    let mut listener = Listener::bind(&address).context(terminal::Failure::ControlBind)?;
    service_startup_diagnostic(started, "control_bound");
    let plane = windows(instance, root.canonicalize()?, catalog_gate.clone());
    let catalog_gate_for_agents = catalog_gate.clone();
    // These reads run in process; `State` is bound once it exists.
    let reader_state: Arc<std::sync::OnceLock<std::sync::Weak<State>>> =
        Arc::new(std::sync::OnceLock::new());
    let admin = airk_https::admin_plane::AdminPlane::new(
        admin_dispatch(root.canonicalize()?, instance),
        instance,
    )
    .with_scope_check(admin_scope_check(root.canonicalize()?));
    let catalog_state = reader_state.clone();
    let admin = admin.with_browser_catalog(Arc::new(move || {
        let state = catalog_state.get().and_then(std::sync::Weak::upgrade);
        Box::pin(async move {
            let state = state.ok_or("service_draining")?;
            open_reads::owner_listing(&state, true).await
        })
    }));
    let evidence_state = reader_state.clone();
    let admin = admin.with_browser_evidence(Arc::new(move |read, context| {
        let state = evidence_state.get().and_then(std::sync::Weak::upgrade);
        Box::pin(async move {
            match state {
                Some(state) => browser_evidence::response(&state, read, context).await,
                None => ControlResponse::Failure {
                    code: "service_draining".into(),
                },
            }
        })
    }));
    // Personal skills need no index, source or catalog, so they need no `State`.
    let skill_state = root.canonicalize()?;
    let admin = admin.with_browser_skills(Arc::new(move || {
        let profile = airk_ipc::personal_skills::Profile::of_account()?;
        Ok(airk_ipc::personal_skills::PersonalSkills::of_release(
            profile,
            skill_state.clone(),
        ))
    }));
    let startup_state = reader_state.clone();
    let admin = admin.with_browser_agent_setup(
        {
            use airk_ipc::agent_clients::setup::ClientSettings;
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            if let Some(root) = airk_process::user_folders::i4_fixture_root() {
                let home = root.join("profile");
                use airk_ipc::agent_clients::UserEnv;
                ClientSettings::new(UserEnv {
                    home: Some(home.to_string_lossy().into_owned()),
                    appdata: Some(home.join("AppData/Roaming").to_string_lossy().into_owned()),
                    ..UserEnv::default()
                })
            } else {
                ClientSettings::of_process()
            }
            #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
            ClientSettings::of_process()
        },
        Arc::new(move |change, allowed| {
            let state = startup_state.get().and_then(std::sync::Weak::upgrade);
            Box::pin(async move { login::startup_settings(state, change, allowed).await })
        }),
    );
    let usage_state = reader_state.clone();
    let admin = admin.with_agent_usage(Arc::new(move || {
        let state = usage_state.get().and_then(std::sync::Weak::upgrade);
        Box::pin(async move { agent_usage::read(&*state.ok_or("service_draining")?).await })
    }));
    let policy_state = reader_state.clone();
    let admin = admin.with_delivery_guard_factory(Arc::new(move |context| {
        let state = policy_state
            .get()
            .and_then(std::sync::Weak::upgrade)
            .context("native policy service unavailable")?;
        read_delivery::factory(&state)(context)
    }));
    let admin = match catalog_gate.clone() {
        Some(gate) => admin
            .with_selection_authority(admin_selection_authority(gate, selection_control.clone()))
            .with_selection_reader(admin_selection_reader(reader_state.clone())),
        None => admin,
    };
    let is_portable = portable_locations.is_some();
    let state = Arc::new(State {
        draining: std::sync::atomic::AtomicBool::new(false),
        http: std::sync::OnceLock::new(),
        checkpoint: Arc::new(checkpoint::Coordinator::new(root, started)?),
        control_root: root.canonicalize()?,
        portable_locations,
        instance,
        policy: policy.clone(),
        started: Instant::now(),
        last_client_activity: Mutex::new(Instant::now()),
        keep_running: Mutex::new(lifecycle::keep_running(root)),
        settings_reads: Default::default(),
        login_startup: Mutex::new(()),
        user: local_ipc::current_user()?,
        executable_sha256: airk_host::runtime_pair::current_executable_sha256()?,
        runtime_sha256: if is_portable {
            None
        } else {
            airk_installer::runtime_install::installed_identity(&std::env::current_exe()?)?
        },
        shutdown: Notify::new(),
        management,
        supervisor,
        sources,
        log: log.clone(),
        catalog_gate,
        legacy_connections,
        native_administrative: Default::default(),
        native_caller: local_ipc::caller_identity()?,
        lifecycle: Mutex::new(None),
        windows: Arc::new(Mutex::new(plane)),
        selection_control,
        admin: Arc::new(admin),
        agents: Mutex::new(agents(instance, catalog_gate_for_agents)),
        root_probes,
        exclusion_probes: Arc::new(root_probes::RootProbes::bounded(4, 2)),
        eyes,
        usage,
    });
    agent_settings::install_settings(&state.control_root);
    let _ = reader_state.set(Arc::downgrade(&state));
    let mut http_task = if let Some((owner, task)) =
        http::Owner::start(&state, ownership.clone()).context(terminal::Failure::HttpStart)?
    {
        state
            .http
            .set(owner)
            .map_err(|_| anyhow::anyhow!("HTTP owner already initialized"))?;
        Some(task)
    } else {
        None
    };
    let mut http_maintenance = tokio::time::interval(Duration::from_secs(60));
    http_maintenance.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Initialization hashes the executable and opens native adapters. None of
    // that time is idle service time: begin the grace only when control can run.
    *state
        .last_client_activity
        .lock()
        .map_err(|_| anyhow::anyhow!("service activity unavailable"))? = Instant::now();
    let admission = Arc::new(Semaphore::new(64));
    let mut connections = JoinSet::new();
    // Idle agent leases are dropped by every lease call and by this sweep,
    // so an unused nonce never outlives its idle bound by more than a tick.
    let mut agent_sweep = tokio::time::interval(Duration::from_secs(30));
    // Setup cannot drain/replace this image between admission and the ready
    // control listener. Its own published candidate was checked separately.
    drop(setup_start_guard);
    agent_sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut idle_tick = tokio::time::interval(Duration::from_secs(1));
    idle_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut usage_tick = tokio::time::interval(agent_usage::SAVE_EVERY);
    usage_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut usage_save = JoinSet::new();
    let mut restart_after_checkpoint = false;
    loop {
        tokio::select! {
            _ = http_maintenance.tick(), if http_task.is_some() => {
                if let Some(owner) = state.http.get() {
                    let owner = owner.clone();
                    terminal::Failure::HttpMaintenance.join(tokio::task::spawn_blocking(move || owner.refresh()).await)?;
                }
            },
            outcome = async { http_task.as_mut().expect("guarded HTTP task").await }, if http_task.is_some() => {
                terminal::Failure::HttpOwner.join(outcome)?;
                return Err(terminal::Failure::HttpOwner.into());
            },
            stream = listener.accept() => {
                let stream = match stream {
                    Ok(stream) => stream,
                    Err(error) if error.downcast_ref::<local_ipc::PeerRejected>().is_some() => {
                        log.record(airk_core::service_logs::LogKind::PeerRejected,None,None);continue;
                    },
                    Err(error) => return Err(error.context(terminal::Failure::ControlAccept)),
                };
                if let Ok(permit) = admission.clone().try_acquire_owned() {
                    let state = state.clone();
                    let connection_log=log.clone();
                    connections.spawn(async move { let _permit = permit;
                        let result=on_heap(|| connection(stream, state)).await;
                        if result.is_err(){connection_log.record(airk_core::service_logs::LogKind::ConnectionFailed,None,None);}
                        result
                    });
                } else {log.record(airk_core::service_logs::LogKind::ControlCapacity,None,None);}
            },
            _ = agent_sweep.tick() => {
                // Lease admission uses the same plane-then-gate order.
                let revoked = state.agents.lock().map(|mut agents| {
                    revoke_nonces_in_gate(state.catalog_gate.as_ref(), agents.sweep().into_nonces())
                });
                if let Ok(revoked) = revoked {
                    revoke_scopes(&state, revoked);
                }
            },
            _ = state.shutdown.notified() => {log.record(airk_core::service_logs::LogKind::ShutdownRequested,None,None);break},
            _ = idle_tick.tick() => {
                if let Some(restart) = state.checkpoint.expire_fence(
                    &state.executable_sha256, Instant::now(), std::time::SystemTime::now(),
                )? {
                    restart_after_checkpoint = restart;
                    log.record(airk_core::service_logs::LogKind::ShutdownRequested, None,None);
                    break;
                }
                if keep_running::idle_ended(&state, !connections.is_empty(), idle_limit) {
                    log.record(airk_core::service_logs::LogKind::IdleExit,None,None);
                    break;
                }
            },
            signal = tokio::signal::ctrl_c() => { signal.context(terminal::Failure::Signal)?; log.record(airk_core::service_logs::LogKind::SignalExit,None,None);break; },
            _ = connections.join_next(), if !connections.is_empty() => {},
            _ = usage_tick.tick(), if usage_save.is_empty() => {
                usage_save.spawn(agent_usage::tick(state.clone()));
            },
            _ = usage_save.join_next(), if !usage_save.is_empty() => {},
        }
    }
    state
        .draining
        .store(true, std::sync::atomic::Ordering::Release);
    if let Some(owner) = state.http.get() {
        owner.stop().context(terminal::Failure::Drain)?;
    }
    if let Some(task) = http_task {
        terminal::Failure::Drain.join(task.await)?;
    }
    // All handlers have finite read/write deadlines and hold no project publication state.
    let _ = tokio::time::timeout(stop_budget::CONNECTION_DRAIN, async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    connections.shutdown().await;
    // No call is answered any more, so this save has the last counts.
    usage_save.shutdown().await;
    let usage = state.usage.clone();
    let last = tokio::task::spawn_blocking(move || usage.save(agent_usage::today()));
    let _ = tokio::time::timeout(stop_budget::USAGE_SAVE, last).await;
    // Service end (selection authority §3.3): revoke every window grant's
    // nonce before the workers drain; no handler holds the windows lock now.
    let ended = match state.windows.lock() {
        Ok(mut windows) => Some(windows.end()),
        Err(_) => None,
    };
    // Every agent lease ends with the service, as window grants do.
    let agents_ended = state
        .agents
        .lock()
        .map(|mut agents| agents.close().into_nonces())
        .unwrap_or_default();
    // Every admin session and its A2 grant ends with the service; the plane
    // revokes their nonces once its lock is released.
    state.admin.end();
    if let Some(ended) = ended {
        let mut nonces = ended.into_nonces();
        nonces.extend(agents_ended);
        let pairs = revoke_nonces_in_gate(state.catalog_gate.as_ref(), nonces);
        if let (false, Some(control)) = (pairs.is_empty(), state.selection_control.clone()) {
            let _ = tokio::time::timeout(
                stop_budget::SELECTION_REVOKE,
                tokio::task::spawn_blocking(move || control.revoke_selection_scopes(pairs)),
            )
            .await;
        }
    }
    let accepted = state
        .lifecycle
        .lock()
        .map_err(|_| anyhow::anyhow!("lifecycle state unavailable"))
        .context(terminal::Failure::Drain)?
        .take();
    drop(state);
    // Supervisors and workers have drained: the accepted record advances.
    if let Some(record) = accepted {
        lifecycle::finish_drain(root, &record).context(terminal::Failure::Drain)?;
        return Ok(());
    }
    if restart_after_checkpoint {
        return Err(checkpoint::LeaseExpired.into());
    }
    Ok(())
}

#[cfg(test)]
use crate::ipc::control::registry_busy_retry;
#[cfg(test)]
use airk_installer::control_client::prebaseline_metadata_method;
pub use airk_installer::control_client::{
    request, request_for_instance, request_for_version, request_for_version_and_instance,
};

#[cfg(test)]
mod registry_retry_tests;

#[cfg(test)]
mod response_delivery_tests;
#[cfg(test)]
mod single_instance_tests;

#[cfg(test)]
mod connection_failure_tests {
    use super::*;
    use airk_core::{
        catalog_management::{CatalogOperation, CatalogRequest},
        identity::Incarnation,
        index_catalog::{CatalogRevision, QueryProjectId},
        service::RequestKey,
    };
    use std::future::ready;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn web_forwarder_rejects_an_owner_change_before_opening_the_owner_pipe() -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let forward = admin_dispatch(
            temp.path().join("unavailable-owner-control"),
            Incarnation::from_bytes([15; 16]),
        );
        let denied = forward(ControlMethod::AgentSettingsApplyOwner {
            request: airk_core::agent_assist::settings::SettingsApply {
                expected_revision: "1".into(),
                section: String::new(),
                changes: Vec::new(),
                restore_all: true,
                remove_section: false,
            },
        })
        .await?;
        assert!(matches!(
            denied,
            ControlResponse::Failure { ref code } if code == "owner_control_required"
        ));
        Ok(())
    }

    fn native_read_gate() -> Result<(
        airk_catalog_control::catalog_admission::NativeCatalogAdmission,
        Incarnation,
    )> {
        let namespace = Incarnation::from_bytes([61; 16]);
        let gate = airk_catalog_control::catalog_admission::NativeCatalogAdmission::new(
            Incarnation::from_bytes([62; 16]),
            namespace,
            CatalogRevision::INITIAL,
            1,
        )?;
        Ok((gate, namespace))
    }

    fn close_native_read_gate(
        gate: &airk_catalog_control::catalog_admission::NativeCatalogAdmission,
        namespace: Incarnation,
    ) -> Result<()> {
        // Close the real admission gate before persistence. This test focuses
        // on the shared delivery boundary; subprocess tests cover trim itself.
        gate.close_request_admission(&CatalogRequest {
            caller: Incarnation::from_bytes([63; 16]),
            key: RequestKey {
                namespace,
                epoch: 1,
                nonce: Incarnation::from_bytes([64; 16]),
            },
            expected_catalog_revision: CatalogRevision::INITIAL,
            operation: CatalogOperation::DeleteProject {
                id: QueryProjectId::from_identity(Incarnation::from_bytes([65; 16])),
                expected_definition_revision: CatalogRevision::INITIAL,
                expected_scope_revision: CatalogRevision::INITIAL,
                expected_defaults_revision: CatalogRevision::INITIAL,
            },
        })?;
        Ok(())
    }

    #[tokio::test]
    async fn outer_native_read_preserves_the_complete_native_envelope() -> Result<()> {
        let (gate, _) = native_read_gate()?;
        let result = serde_json::json!({
            "value":"original café source",
            "publication":{"token":"fixture-revision"},
            "coverage":{"complete":false,"unknown":["physical_cleanup"]},
            "cursor":"fixture-continuation",
            "policy":{"epoch":4,"physical_cleanup_pending":true},
            "retry":{"code":"fixture","details":{"retained":true}}
        });
        let mut expected = Vec::new();
        crate::service_ipc::write_frame(
            &mut expected,
            &ControlResponse::NativeRead {
                result: result.clone(),
            },
        )?;
        let (mut reader, mut writer) = tokio::io::duplex(16);
        let writing = tokio::spawn(async move {
            let outcome =
                deliver_native_read(&mut writer, &gate, ready(Ok(())), |_| async { Ok(result) })
                    .await;
            drop(writer);
            outcome
        });
        let mut actual = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), reader.read_to_end(&mut actual)).await??;
        assert!(writing.await??.is_none());
        assert_eq!(actual, expected);
        Ok(())
    }

    #[tokio::test]
    async fn outer_native_read_refuses_a_completed_producer_after_native_admission_close()
    -> Result<()> {
        let (gate, namespace) = native_read_gate()?;
        let (started, producer_started) = tokio::sync::oneshot::channel();
        let (complete, released) = tokio::sync::oneshot::channel();
        let (mut reader, mut writer) = tokio::io::duplex(16);
        let owner = gate.clone();
        let writing = tokio::spawn(async move {
            // The producer is controlled fixture work; the outer handler seam,
            // native ticket, framing and byte transport are production code.
            let outcome = deliver_native_read(&mut writer, &owner, ready(Ok(())), |_| async {
                let _ = started.send(());
                released.await?;
                Ok(serde_json::json!({"forbidden":"old worker result"}))
            })
            .await;
            drop(writer);
            outcome
        });
        producer_started.await?;
        close_native_read_gate(&gate, namespace)?;
        complete
            .send(())
            .map_err(|_| anyhow::anyhow!("producer fixture disappeared"))?;
        let outcome = writing.await?;
        assert!(
            outcome.is_err(),
            "a post-production fence cannot become an unguarded fallback"
        );
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        assert!(bytes.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn outer_native_read_stops_backpressured_bytes_without_fallback_after_gate_close()
    -> Result<()> {
        let (gate, namespace) = native_read_gate()?;
        let (mut reader, mut writer) = tokio::io::duplex(1);
        let owner = gate.clone();
        let writing = tokio::spawn(async move {
            let outcome = deliver_native_read(&mut writer, &owner, ready(Ok(())), |_| async {
                Ok(serde_json::json!({"forbidden":"old worker result".repeat(64)}))
            })
            .await;
            drop(writer);
            outcome
        });
        let mut prefix = [0; 1];
        reader.read_exact(&mut prefix).await?;
        close_native_read_gate(&gate, namespace)?;
        // Releasing actual channel capacity wakes the pending write. Its next
        // poll must recheck the close without appending a fallback frame.
        let mut remainder = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), reader.read_to_end(&mut remainder)).await??;
        assert!(writing.await?.is_err());
        assert!(
            prefix.len() + remainder.len() < 4,
            "even the old frame header must remain incomplete"
        );
        Ok(())
    }

    #[tokio::test]
    async fn outer_native_read_does_not_poll_a_producer_under_closed_admission() -> Result<()> {
        let (gate, namespace) = native_read_gate()?;
        close_native_read_gate(&gate, namespace)?;
        let (mut reader, mut writer) = tokio::io::duplex(16);
        let called = std::sync::atomic::AtomicBool::new(false);
        let fallback = deliver_native_read(&mut writer, &gate, ready(Ok(())), |_| async {
            called.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(serde_json::json!({"forbidden":"unadmitted result"}))
        })
        .await?;
        assert!(!called.load(std::sync::atomic::Ordering::SeqCst));
        assert!(
            matches!(fallback, Some(ControlResponse::Failure { code }) if code == "native_administrative_connection_rebind")
        );
        drop(writer);
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        assert!(bytes.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn outer_native_read_settles_a_started_read_after_disconnect() -> Result<()> {
        use std::task::Poll;

        let (gate, _) = native_read_gate()?;
        let (caller, mut stream) = tokio::io::duplex(16);
        let (release, hold) = tokio::sync::oneshot::channel();
        let serving = deliver_native_read(&mut stream, &gate, ready(Ok(())), |_| async {
            hold.await?;
            Ok(serde_json::json!({"settings": "completed"}))
        });
        tokio::pin!(serving);
        std::future::poll_fn(|cx| {
            assert!(
                serving.as_mut().poll(cx).is_pending(),
                "read started and is held"
            );
            Poll::Ready(())
        })
        .await;
        drop(caller);
        std::future::poll_fn(|cx| {
            assert!(
                serving.as_mut().poll(cx).is_pending(),
                "started read still settles"
            );
            Poll::Ready(())
        })
        .await;
        release.send(()).expect("read producer is alive");
        assert!(
            serving.await.is_err(),
            "the closed pipe cannot receive protected bytes"
        );
        Ok(())
    }

    #[test]
    fn authority_refusal_remains_permanent_across_both_connection_routes() {
        let error = anyhow::Error::new(airk_core::scoped_reads::ScopeReadRefused)
            .context("native connection admission");
        for fallback in [
            "project_unavailable_or_busy",
            "scoped_connection_unavailable",
        ] {
            assert_eq!(
                super::connection_failure_code(&error, fallback),
                "scoped_read_unavailable"
            );
            assert_eq!(
                super::connection_failure_code(&anyhow::anyhow!("busy"), fallback),
                fallback
            );
        }
    }
}

#[cfg(test)]
mod window_selection_revocation_tests {
    use super::*;
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        index_catalog::CatalogRevision,
        scoped_reads::SelectionScopeRef,
        service::{WindowLease, WindowScopeSelection},
    };

    const INSTANCE: [u8; 16] = [0xe1; 16];

    fn gate() -> airk_catalog_control::catalog_admission::NativeCatalogAdmission {
        airk_catalog_control::catalog_admission::NativeCatalogAdmission::new(
            Incarnation::from_bytes(INSTANCE),
            Incarnation::from_bytes([0x0a; 16]),
            CatalogRevision::try_from(12u64).unwrap(),
            1,
        )
        .unwrap()
    }

    /// A plane whose stored grants register with `gate`, as `windows`
    /// wires it, under a fixed clock and fixed identifiers.
    fn plane(
        gate: &airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    ) -> window_plane::WindowPlane {
        let registrar = gate.clone();
        let mut nonces = 0u8;
        window_plane::WindowPlane::new(
            Incarnation::from_bytes(INSTANCE),
            Box::new(|| 0),
            Box::new(|| Incarnation::from_bytes([0xa0; 16])),
            Box::new(|| WindowLease::from_bytes([0x1a; 32])),
            Box::new(|_: &WindowScopeSelection| Err("unused".into())),
        )
        .with_selection_authority(
            Box::new(move || {
                nonces += 1;
                Incarnation::from_bytes([0x90 + nonces; 16])
            }),
            Some(Box::new(move |selection: &SelectionScopeRef| {
                registrar.register_selection(selection).map_err(|_| ())
            })),
        )
    }

    fn selection() -> WindowScopeSelection {
        serde_json::from_value(serde_json::json!({
            "namespace": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
            "expected_catalog_revision": 12,
            "index_ids": ["idx_01010101010101010101010101010101"],
            "project_ids": ["prj_02020202020202020202020202020202"],
        }))
        .unwrap()
    }

    fn selection_ref(nonce: u8) -> SelectionScopeRef {
        SelectionScopeRef {
            owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
            grant_nonce: Incarnation::from_bytes([nonce; 16]),
            service_instance: Incarnation::from_bytes(INSTANCE),
            scope_identity: Sha256Digest::from_bytes([0x5c; 32]),
            catalog_revision: CatalogRevision::try_from(12u64).unwrap(),
        }
    }

    /// A stored grant's nonce is live in the gate (a second registration of
    /// it is refused); replacing and closing revoke the dropped nonces
    /// there, so each can be registered again only after its revocation.
    #[tokio::test]
    async fn dropped_window_grants_are_revoked_in_the_gate() {
        let gate = gate();
        let windows = Mutex::new(plane(&gate));
        let opened = windows
            .lock()
            .unwrap()
            .dispatch(&ControlMethod::WindowOpen {
                label: "a".into(),
                owner_pid: 1,
            });
        assert!(revoke_in_gate(Some(&gate), opened.unwrap().1).is_empty());
        let (id, lease) = (
            Incarnation::from_bytes([0xa0; 16]),
            WindowLease::from_bytes([0x1a; 32]),
        );
        let check = |selection: WindowScopeSelection| {
            std::future::ready(Ok((
                Sha256Digest::from_bytes([0x5c; 32]),
                selection.expected_catalog_revision,
            )))
        };
        let (granted, dropped) =
            window_plane::grant_unlocked(&windows, &id, &lease, &selection(), check).await;
        assert!(matches!(
            granted,
            ControlResponse::WindowScopeGranted { .. }
        ));
        assert!(revoke_in_gate(Some(&gate), dropped).is_empty());
        assert!(
            gate.register_selection(&selection_ref(0x91)).is_err(),
            "live"
        );
        // Replace: the first nonce is dropped and revoked.
        let (_, replaced) =
            window_plane::grant_unlocked(&windows, &id, &lease, &selection(), check).await;
        assert!(gate.register_selection(&selection_ref(0x91)).is_err());
        assert!(revoke_in_gate(Some(&gate), replaced).is_empty());
        assert!(gate.register_selection(&selection_ref(0x91)).is_ok());
        // Close: the second nonce.
        let close = ControlMethod::WindowClose {
            window_id: id,
            lease: lease.clone(),
        };
        let (closed, dropped) = windows.lock().unwrap().dispatch(&close).unwrap();
        assert!(matches!(closed, ControlResponse::WindowClosed {}));
        assert!(gate.register_selection(&selection_ref(0x92)).is_err());
        assert!(revoke_in_gate(Some(&gate), dropped).is_empty());
        assert!(gate.register_selection(&selection_ref(0x92)).is_ok());
        // Without a gate nothing is revoked or sent.
        assert!(revoke_in_gate(None, windows.lock().unwrap().end()).is_empty());
    }
}

#[cfg(test)]
mod connection_setup_contract_tests {
    use super::*;
    /// Change-log entry 67: a catalog fence in flight at the begin side is
    /// the `catalog_admission_pending` fence code, distinct from queue pressure.
    #[test]
    fn begin_side_catalog_admission_pending_is_the_busy_code() {
        let error =
            anyhow::Error::new(airk_catalog_control::catalog_admission::CatalogAdmissionPending)
                .context("connection admission");
        assert_eq!(
            connection_failure_code(&error, "scoped_connection_unavailable"),
            "catalog_admission_pending"
        );
    }
    /// A look at the registered folders that did not come in time, or that no
    /// longer fits the rows, says nothing about the scope. The agent may repeat
    /// its call.
    #[test]
    fn a_look_that_did_not_come_in_time_may_be_repeated() {
        use airk_store::service::registry::{SavedScopeExpired, catalog::look::LookMissing};
        let expired = anyhow::Error::new(SavedScopeExpired);
        let missing = anyhow::Error::new(LookMissing(Default::default()));
        for error in [expired, missing] {
            let error = error.context("catalog_connection_outcome_unknown");
            for fallback in ["scoped_connection_unavailable", "scoped_read_unavailable"] {
                assert_eq!(connection_failure_code(&error, fallback), "registry_busy");
            }
        }
    }
    #[test]
    fn only_known_typed_pre_query_pending_errors_become_busy_codes() {
        use airk_supervisor::project_supervisor::ConnectionSetupPending as Pending;
        for pending in [
            Pending::Queue,
            Pending::Draining,
            Pending::ResidentCapacity,
            Pending::RestartBackoff,
        ] {
            let expected = pending.code();
            let error = anyhow::Error::new(pending).context("connection admission");
            assert_eq!(
                connection_failure_code(&error, "scoped_connection_unavailable"),
                expected
            );
            assert_eq!(
                connection_failure_code(
                    &anyhow::anyhow!(expected),
                    "scoped_connection_unavailable"
                ),
                "scoped_connection_unavailable"
            );
        }
        for message in [
            "catalog native outcome unknown",
            "native catalog exchange outcome unknown",
            "project owner role is draining",
            "project restart circuit exhausted",
            "native scoped worker role changed",
        ] {
            assert_eq!(
                connection_failure_code(&anyhow::anyhow!(message), "scoped_connection_unavailable"),
                "scoped_connection_unavailable"
            );
        }
    }
}

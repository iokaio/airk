// SPDX-License-Identifier: Apache-2.0
//! Native foreground service control loop, independent of project stores and queries.
use crate::local_ipc::{self, Listener, Stream};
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
mod agent_hooks;
mod agent_plane;
mod agents;
mod answer_jobs;
mod arbiter;
mod browser_workbench;
#[cfg(all(feature = "local-inference", feature = "test-support"))]
pub use arbiter::evaluation::{EvaluationOwner, EvaluationRestartSettlement, EvaluationResult};
mod case_receipts;
pub(crate) mod checkpoint;
mod configuration;
mod explorer;
mod first_start;
mod folders;
mod http;
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
mod i4_fixture;
mod journal;
mod lifecycle;
mod login;
mod native_admin;
mod open_reads;
mod policy_writer;
mod record_transfer;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod recording;
mod registration;
mod resolve;
mod scope_grant;
mod scoped_logs;
mod source_delivery;
mod stop_budget;
mod storage;
mod tools_call;
mod usage;
mod window_plane;
mod workbench_reads;
mod workbench_scoring;

fn connection_failure_code<'a>(error: &anyhow::Error, fallback: &'a str) -> &'a str {
    if error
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
    } else if error.is::<airk_core::scoped_reads::ScopeReadRefused>() {
        "scoped_read_unavailable"
    } else {
        fallback
    }
}

pub use airk_frontend::usage_client::administrative_read;

struct State {
    draining: std::sync::atomic::AtomicBool,
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    scoring_acquisition: Arc<workbench_scoring::acquisition::Owner>,
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    scoring_runtime: workbench_scoring::runtime::Owner,
    arbiter: Option<arbiter::Owner>,
    http: std::sync::OnceLock<Arc<http::Owner>>,
    checkpoint: Arc<checkpoint::Coordinator>,
    control_root: std::path::PathBuf,
    instance: airk_core::identity::Incarnation,
    policy: Arc<Mutex<Broker>>,
    started: Instant,
    last_client_activity: Mutex<Instant>,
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
    /// W1-W8 and M12 (split step 3f.2): this instance's windows, in memory.
    windows: Mutex<window_plane::WindowPlane>,
    /// Sends `RevokeScope` for the selection scopes of dropped window grants
    /// (selection authority §3.3); present with the catalog gate.
    selection_control: Option<airk_supervisor::project_supervisor::CatalogControlHandle>,
    /// A1 launch codes and admin sessions (split Phase 5), in memory.
    admin: Arc<airk_https::admin_plane::AdminPlane>,
    /// U105/U106(d): open agent selection leases, in memory.
    agents: Mutex<agent_plane::AgentPlane>,
    /// The Answer job table (final plan section 12.4.1), in memory. The
    /// project owners that run in this service find it by control root
    /// (`answer_jobs::for_control`) for as long as this state holds it.
    _answer_jobs: Arc<answer_jobs::ServiceAnswerJobs>,
    /// Client hook sessions (`agent_hooks`): working state in memory, supplied facts also in a file.
    agent_hooks: Mutex<agent_hooks::Hooks>,
    workbench_reads: crate::workbench_records::reads::Owner,
    browser_workbench: browser_workbench::Registry,
    record_transfer_reviews: record_transfer::Reviews,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    recording: std::sync::OnceLock<Arc<recording::Recording>>,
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
                Some(gate) => gate.register_selection(selection).map_err(|_| ()),
                None => Err(()),
            },
        ),
    )
}

/// The window plane with the system clock (Unix milliseconds) and the OS
/// random source for window, draft and handoff ids, 256-bit leases and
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
        Box::new(move |_| random()),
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

/// [`revoke_dropped`] for the agent plane's dropped leases.
fn revoke_agent_dropped(state: &State, dropped: agent_plane::Dropped) {
    revoke_scopes(
        state,
        revoke_nonces_in_gate(state.catalog_gate.as_ref(), dropped.into_nonces()),
    );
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

/// The admin plane's A2 read (selection authority S2): the W4 selection read
/// path under the session's grant, in process.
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
            let decoded = match tools_call::read_context(&read.tool, read.read_attempt) {
                Ok(context) => context,
                Err(error) => return tools_call::failed(&error),
            };
            let context = read.parent_context.map_or_else(
                || decoded.clone(),
                |parent| parent.narrowed(decoded.deadline()),
            );
            if let Err(error) = tools_call::require_live(&context) {
                return tools_call::failed(&error);
            }
            let grant = tools_call::SelectionGrant {
                selection: read.selection,
                scope_identity: read.scope_identity,
                selection_ref: read.selection_ref,
            };
            if matches!(
                read.tool.as_str(),
                record_transfer::BROWSER_PREVIEW | record_transfer::BROWSER_DETAIL
            ) {
                return record_transfer::browser_read(
                    &state,
                    &grant,
                    &read.tool,
                    read.arguments,
                    context,
                )
                .await;
            }
            match tools_call::selection_read(
                &state,
                &grant,
                read.tool,
                read.arguments,
                read.mode,
                read.client,
                context,
                match read.caller {
                    airk_https::admin_plane::SelectedReadCaller::Browser => {
                        crate::workbench_records::reads::Caller::Browser
                    }
                    airk_https::admin_plane::SelectedReadCaller::BrowserDetail(reference) => {
                        crate::workbench_records::reads::Caller::BrowserDetail(reference)
                    }
                    airk_https::admin_plane::SelectedReadCaller::NativeOwner => {
                        crate::workbench_records::reads::Caller::Owner
                    }
                },
            )
            .await
            {
                Ok(result) => ControlResponse::ToolResult { result },
                Err(tools_call::SelectionRead::Refused(code)) => {
                    ControlResponse::Failure { code: code.into() }
                }
                Err(tools_call::SelectionRead::Failed(error)) => tools_call::failed(&error),
            }
        })
    })
}

/// The admin plane's A2 catalog check: the shared `scope_grant` check, off
/// the async workers.
fn admin_scope_check(control: std::path::PathBuf) -> airk_https::admin_plane::ScopeCheck {
    Arc::new(move |selection, context| {
        let control = control.clone();
        Box::pin(async move { blocking_scope_check(control, selection, context.as_ref()).await })
    })
}

/// The real outer NativeRead seam. A fixture may supply the producer for race
/// tests, but admission, framing and byte delivery use the native gate. Only a
/// failure before protected bytes may return to the ordinary failure writer.
async fn deliver_native_read<S, F>(
    stream: &mut S,
    gate: &airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    produce: F,
) -> Result<Option<ControlResponse>>
where
    S: tokio::io::AsyncWrite + Unpin,
    F: std::future::Future<Output = Result<serde_json::Value>>,
{
    let unavailable = || {
        Some(ControlResponse::Failure {
            code: "native_administrative_connection_rebind".into(),
        })
    };
    let Some(ticket) = gate
        .catalog_clock()
        .and_then(|clock| gate.begin_issue(clock.namespace, clock.revision).ok())
    else {
        return Ok(unavailable());
    };
    let Ok(result) = produce.await else {
        return Ok(unavailable());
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

async fn connection(
    mut stream: Stream,
    state: Arc<State>,
    #[cfg(windows)] peer: Option<local_ipc::NativePeer>,
) -> Result<()> {
    #[cfg(windows)]
    let peer = peer.map(Arc::new);
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let hook_deadline = Instant::now() + Duration::from_secs(5);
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
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let attestation = if matches!(
        &request.method,
        ControlMethod::WorkbenchRegisterHelper { .. }
            | ControlMethod::WindowOpen { .. }
            | ControlMethod::WindowScopeGrant { .. }
            | ControlMethod::AgentHookReceipt { .. }
    ) {
        Some(local_ipc::server_peer(&stream))
    } else {
        None
    };
    #[cfg(target_os = "linux")]
    let proof_unavailable = attestation.as_ref().is_some_and(|result| {
        result
            .as_ref()
            .is_err_and(|error| error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>())
    });
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let peer = attestation.and_then(Result::ok).map(Arc::new);
    let instance_matches = request
        .expected_instance
        .is_none_or(|expected| expected == state.instance);
    if request.protocol == PROTOCOL_VERSION
        && request.expected_instance == Some(state.instance)
        && let ControlMethod::WorkbenchRegisterHelper {
            project,
            working_directory,
            owner_id,
        } = &request.method
    {
        #[cfg(target_os = "linux")]
        if proof_unavailable {
            return local_ipc::write_message(
                &mut stream,
                &ControlResponse::Failure {
                    code: "workbench_helper_peer_proof_unavailable".into(),
                },
                airk_ipc::workbench::HELPER_FRAME_DEADLINE,
            )
            .await;
        }
        return browser_workbench::register(
            stream,
            state,
            *project,
            working_directory,
            *owner_id,
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            peer,
        )
        .await;
    }
    let mut delivery_context = if request.protocol == PROTOCOL_VERSION && instance_matches {
        match &request.method {
            ControlMethod::ToolsCall {
                tool,
                arguments,
                read_attempt,
                ..
            } => match tools_call::read_context(tool, *read_attempt)
                .and_then(|context| tools_call::admit_context(tool, arguments, context))
            {
                Ok(context) => Some(
                    context.with_delivery_guard_factory(arbiter::policy_delivery::factory(&state)),
                ),
                Err(error) => {
                    return local_ipc::write_message_limited(
                        &mut stream,
                        &tools_call::failed(&error),
                        Duration::from_secs(5),
                        request.method.response_frame_budget(),
                    )
                    .await;
                }
            },
            _ => None,
        }
    } else {
        None
    };
    let answer_delivery = matches!(&request.method,ControlMethod::ToolsCall {tool,..} if airk_core::tool_names::operation(tool)=="answer");
    if answer_delivery && let Some(context) = &delivery_context {
        source_delivery::retain_epoch(&state, context)?;
    }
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
        && !matches!(
            request.method,
            ControlMethod::Health
                | ControlMethod::AgentHookCapabilities {}
                | ControlMethod::AgentHookPromptContext { .. }
        )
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
            ControlMethod::NativeRead {
                project,
                request,
                usage_client,
            } => match state.catalog_gate.as_ref() {
                Some(gate) => {
                    match deliver_native_read(
                        &mut stream,
                        gate,
                        state.native_administrative.read(
                            &state.management,
                            gate,
                            state.native_caller,
                            project,
                            request,
                            usage_client,
                        ),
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
            ControlMethod::WorkbenchRecordsOwner { request } => {
                record_transfer::respond(state.clone(), request).await
            }
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            ControlMethod::WindowOpen { label, owner_pid } => {
                let (response, shutdown) = canonical_control(
                    state.clone(),
                    ControlMethod::WindowOpen { label, owner_pid },
                    None,
                    delivery_context.clone(),
                )
                .await?;
                if let (
                    ControlResponse::WindowOpened {
                        window_id, lease, ..
                    },
                    Some(peer),
                ) = (&response, &peer)
                    && let Ok(mut windows) = state.windows.lock()
                {
                    windows.pin_recording_peer(*window_id, lease, peer.clone());
                }
                debug_assert!(!shutdown);
                response
            }
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            ControlMethod::WindowScopeGrant {
                window_id,
                lease,
                selection,
            } => {
                if let Ok(mut windows) = state.windows.lock() {
                    windows.check_recording_grant_peer(window_id, &lease, peer.as_deref());
                }
                canonical_control(
                    state.clone(),
                    ControlMethod::WindowScopeGrant {
                        window_id,
                        lease,
                        selection,
                    },
                    None,
                    delivery_context.clone(),
                )
                .await?
                .0
            }
            ControlMethod::WorkbenchPermissionApply { update } => {
                agent_hooks::permission_apply(&update)
            }
            ControlMethod::AgentSettingsApplyOwner { request }
                if request.enables_workbench_scoring() =>
            {
                ControlResponse::Failure {
                    code: "scoring_download_confirmation_required".into(),
                }
            }
            ControlMethod::AgentSettingsApplyOwner { request } => {
                #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
                {
                    if request.changes_workbench_scoring() {
                        let response = state.scoring_runtime.apply_settings(&request);
                        if let ControlResponse::AgentSettings { document } = &response
                            && !workbench_scoring::scoring_requested(document)
                        {
                            state.scoring_acquisition.cancel_active();
                        }
                        response
                    } else {
                        agent_hooks::settings_apply(&request, true)
                    }
                }
                #[cfg(not(all(
                    windows,
                    target_arch = "x86_64",
                    feature = "workbench-scoring-windows"
                )))]
                agent_hooks::settings_apply(&request, true)
            }
            ControlMethod::AgentHookReceipt {
                service_sha256,
                mut event,
            } => {
                use crate::workbench_records::binding::{ReceiptFence, qualify_legacy_receipt};
                match qualify_legacy_receipt(
                    &event,
                    ReceiptFence::InstalledImage {
                        expected: service_sha256,
                        actual: &state.executable_sha256,
                    },
                    cfg!(any(windows, target_os = "linux", target_os = "macos")),
                    agent_hooks::recording_receipts_enabled(&state),
                ) {
                    Ok(qualified) => {
                        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                        if let (Some(recording), Some(peer), Some(receipt)) =
                            (state.recording.get(), peer.as_deref(), qualified.as_ref())
                        {
                            recording.hook(peer, receipt, hook_deadline).await;
                        }
                        if qualified.is_none() {
                            event.command_result = None;
                        }
                        event.failure_link = None;
                        ControlResponse::AgentHook {
                            reply: agent_hooks::event(&state, event).await,
                        }
                    }
                    Err(code) => ControlResponse::Failure { code: code.into() },
                }
            }
            mut method => {
                if let ControlMethod::AgentHook { event } = &mut method {
                    use crate::workbench_records::binding::{ReceiptFence, qualify_legacy_receipt};
                    let fence = if request.expected_instance.is_some() {
                        ReceiptFence::Instance
                    } else {
                        ReceiptFence::Ordinary
                    };
                    if qualify_legacy_receipt(
                        event,
                        fence,
                        cfg!(any(windows, target_os = "linux", target_os = "macos")),
                        false,
                    )
                    .ok()
                    .flatten()
                    .is_none()
                    {
                        event.command_result = None;
                    }
                    event.failure_link = None;
                }
                let (response, requested_shutdown) =
                    canonical_control(state.clone(), method, None, delivery_context.clone())
                        .await?;
                shutdown |= requested_shutdown;
                response
            }
        }
    };
    if answer_delivery
        && let (Some(context), ControlResponse::ToolResult { result }) =
            (&delivery_context, &response)
    {
        context.retain_delivery_for(result)?;
    }
    if matches!(response, ControlResponse::AdminNativeChunk { .. })
        && let Some((session, id)) = admin_delivery
    {
        delivery_context = state.admin.native_delivery_context(&session, id)?;
    }
    if let ControlResponse::Failure { code, .. }
    | ControlResponse::CatalogOutcomeUnknown { code, .. }
    | ControlResponse::SourceChangeBusy { code, .. }
    | ControlResponse::SourceChangeResolutionOutcomeUnknown { code, .. } = &response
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
            tools_call::require_live(context)?;
            let mut writer = policy_writer::PolicyWriter {
                inner: &mut stream,
                context,
            };
            tokio::time::timeout_at(
                tokio::time::Instant::from_std(context.deadline()),
                local_ipc::write_message_limited(
                    &mut writer,
                    &response,
                    Duration::from_secs(5),
                    response_budget,
                ),
            )
            .await
            .context("original native delivery deadline exhausted")?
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

/// Canonical control behavior shared by the authenticated pipe and native Admin.
/// Boxed at this boundary so the private facade cannot form an async type cycle.
type ControlFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<(ControlResponse, bool)>> + Send>>;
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
        if effect_check.is_some() && scoring_owner_control(&method) {
            return Ok((
                ControlResponse::Failure {
                    code: "owner_control_required".into(),
                },
                false,
            ));
        }
        let mut shutdown = matches!(method, ControlMethod::Shutdown);
        let resident_only = matches!(method, ControlMethod::ArbiterResidentFocusRank { .. });
        let response = match method {
            method @ (ControlMethod::AdminNativeOpen { .. }
            | ControlMethod::AdminNativeCall { .. }
            | ControlMethod::AdminNativeRead { .. }
            | ControlMethod::AdminNativeCancel { .. }
            | ControlMethod::AdminNativeClose { .. }) => {
                native_admin::response(state.clone(), method).await
            }
            ControlMethod::WorkbenchRegisterHelper { .. } => ControlResponse::Failure {
                code: "workbench_owner_unverified".into(),
            },
            ControlMethod::ScopedLogs { request } => {
                if effect_check.is_some() {
                    ControlResponse::Failure {
                        code: "admin_scope_not_granted".into(),
                    }
                } else {
                    scoped_logs::read(state.control_root.clone(), request, None).await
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
            ControlMethod::StartEmbedding => state.supervisor.start_embedding().await,
            ControlMethod::EmbeddingStatus => state.supervisor.embedding_status().await,
            ControlMethod::StopEmbedding { worker, force } => {
                state.supervisor.stop_embedding(worker, force).await
            }
            ControlMethod::SourceStatus => state.sources.status(),
            ControlMethod::Arbiter { request }
                if arbiter::device_management::current_request(&request) =>
            {
                match &state.arbiter {
                    Some(owner) => match owner
                        .manage_device(request, &state.supervisor, effect_check.clone())
                        .await
                    {
                        Ok(observation) => ControlResponse::ArbiterDevice {
                            observation: Box::new(observation),
                        },
                        Err(error) => arbiter::failure(error),
                    },
                    None => ControlResponse::Failure {
                        code: "scoring_profile_retired".into(),
                    },
                }
            }
            ControlMethod::ArbiterImportDevice { request } => match &state.arbiter {
                Some(owner) => match owner
                    .import_device(*request, &state.supervisor, effect_check.clone())
                    .await
                {
                    Ok(observation) => ControlResponse::ArbiterDevice {
                        observation: Box::new(observation),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "scoring_profile_retired".into(),
                },
            },
            ControlMethod::Arbiter { request } => match &state.arbiter {
                Some(owner) => match owner
                    .manage(request, &state.supervisor, effect_check.clone())
                    .await
                {
                    Ok(observation) => ControlResponse::Arbiter {
                        observation: Box::new(observation),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "scoring_profile_retired".into(),
                },
            },
            ControlMethod::ArbiterImport { request } => match &state.arbiter {
                Some(owner) => match owner.import(*request, &state.supervisor).await {
                    Ok(observation) => ControlResponse::ArbiterImport {
                        observation: Box::new(observation),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "scoring_profile_retired".into(),
                },
            },
            ControlMethod::ArbiterDeviceRead {
                worker,
                authority,
                publication,
                read_attempt,
            } => match &state.arbiter {
                Some(owner) => {
                    match owner.device_read_status(worker, authority, publication, read_attempt) {
                        Ok(observation) => ControlResponse::ArbiterDeviceRead {
                            observation: Box::new(observation),
                        },
                        Err(error) => arbiter::failure(error),
                    }
                }
                None => ControlResponse::Failure {
                    code: "arbiter_catalog_required".into(),
                },
            },
            ControlMethod::ArbiterApplication {
                worker,
                authority,
                publication,
            } => match &state.arbiter {
                Some(owner) => match owner.application(worker, authority, publication) {
                    Ok(application) => ControlResponse::ArbiterApplication {
                        application: Box::new(application),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => match workbench_scoring::ordinary_application(
                    &state,
                    worker,
                    authority,
                    publication,
                ) {
                    Ok(application) => ControlResponse::ArbiterApplication {
                        application: Box::new(application),
                    },
                    Err(error) => arbiter::failure(error),
                },
            },
            ControlMethod::ArbiterFocusApplication {
                worker,
                authority,
                publication,
            } => match &state.arbiter {
                Some(owner) => match owner.focus_application(worker, authority, publication) {
                    Ok(application) => ControlResponse::ArbiterFocusApplication {
                        application: application.map(Box::new),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::ArbiterFocusApplication { application: None },
            },
            ControlMethod::ArbiterFocusRank { request }
            | ControlMethod::ArbiterResidentFocusRank { request } => match &state.arbiter {
                Some(owner) => match owner
                    .focus_rank(*request, resident_only, &state.supervisor)
                    .await
                {
                    Ok(response) => ControlResponse::ArbiterFocusRank {
                        response: response.map(Box::new),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "arbiter_catalog_required".into(),
                },
            },
            ControlMethod::ArbiterCardModel {
                worker,
                authority,
                publication,
            } => match &state.arbiter {
                Some(owner) => match owner.card_model(worker, authority, publication) {
                    Ok(model) => ControlResponse::ArbiterCardModel { model },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "arbiter_catalog_required".into(),
                },
            },
            ControlMethod::ArbiterScoreCards { request } => match &state.arbiter {
                Some(owner) => match owner.score_cards(*request, &state.supervisor).await {
                    Ok(advice) => ControlResponse::ArbiterCardAdvice {
                        advice: advice.map(Box::new),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "arbiter_catalog_required".into(),
                },
            },
            ControlMethod::ArbiterFocusBatch { request } => match &state.arbiter {
                Some(owner) => match owner.focus_batch(*request, &state.supervisor).await {
                    Ok(response) => ControlResponse::ArbiterFocusBatch {
                        response: response.map(Box::new),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "arbiter_catalog_required".into(),
                },
            },
            ControlMethod::ArbiterNextRead { request } => match &state.arbiter {
                Some(owner) => match owner.next_read(*request, &state.supervisor).await {
                    Ok(advice) => ControlResponse::ArbiterAdvice {
                        advice: advice.map(Box::new),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "arbiter_catalog_required".into(),
                },
            },
            ControlMethod::ArbiterContextAction { request } => match &state.arbiter {
                Some(owner) => match owner.context_action(*request, &state.supervisor).await {
                    Ok(advice) => ControlResponse::ArbiterContextActionAdvice {
                        advice: advice.map(Box::new),
                    },
                    Err(error) => arbiter::failure(error),
                },
                None => ControlResponse::Failure {
                    code: "arbiter_catalog_required".into(),
                },
            },
            ControlMethod::Resources => state.supervisor.resource_status(),
            ControlMethod::ConfigureResources { configuration } => {
                update_resources(
                    &state,
                    airk_supervisor::project_supervisor::ResourceUpdate::Replace(configuration),
                )
                .await
            }
            ControlMethod::SetGpuAllowed(setting) => {
                update_resources(
                    &state,
                    airk_supervisor::project_supervisor::ResourceUpdate::Gpu(setting),
                )
                .await
            }
            ControlMethod::ToolsCatalog { detail } => {
                let mut catalog = airk_mcp::unified::tools();
                catalog.extend(airk_mcp::workbench_reads::tools());
                airk_frontend::tool_catalog::response_from(&detail, catalog)?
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
            // M10: the report `model-catalog` printed, unchanged.
            ControlMethod::ModelCatalog {} => {
                match airk_kernel::inspect_model_catalog().and_then(|catalog| {
                    let mut document = serde_json::to_value(catalog)?;
                    document["bundled_model"] =
                        serde_json::json!({"manifest": airk_host::bundled_assets::manifest()?});
                    Ok(document)
                }) {
                    Ok(document) => ControlResponse::ModelCatalog { document },
                    Err(error) => ControlResponse::UsageReadFailed {
                        message: tools_call::failure_message(&error),
                        native: None,
                    },
                }
            }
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
            ControlMethod::AdminScopeGrant { .. } => ControlResponse::Failure {
                code: "admin_session_required".into(),
            },
            // W1-W3, W4b, W5-W8 and M12 (split step 3f.2): in memory.
            method @ (ControlMethod::WindowOpen { .. }
            | ControlMethod::WindowRenew { .. }
            | ControlMethod::WindowClose { .. }
            | ControlMethod::WindowScopeRelease { .. }
            | ControlMethod::AssistanceWindows {}
            | ControlMethod::AssistanceSubmit { .. }
            | ControlMethod::AssistanceDrain { .. }
            | ControlMethod::HandoffPublish { .. }
            | ControlMethod::ExplorerHandoff { .. }) => {
                let dispatched = match state.windows.lock() {
                    Ok(mut windows) => windows.dispatch(&method),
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
            ControlMethod::ExplorerOffline {
                operation,
                arguments,
                document,
                project,
            } => explorer::run(operation, arguments, document, project),
            ControlMethod::UsageDocument { project, read } => {
                usage::document(&state.control_root, project, read).await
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
                let answer = tokio::task::spawn_blocking(move || {
                    native_admin::check_effect(effect_check.as_ref())?;
                    storage::inventory(&storage::served_locations(&control)?)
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
                let answer = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
                    native_admin::check_effect(effect_check.as_ref())?;
                    let plan =
                        storage::purge_plan(kind, &storage::served_locations(&control)?, &log)?;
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
                let answer = tokio::task::spawn_blocking(move || {
                    native_admin::check_effect(effect_check.as_ref())?;
                    storage::purge(
                        kind,
                        plan_digest,
                        &storage::served_locations(&control)?,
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
                let control = state.control_root.clone();
                let answer = tokio::task::spawn_blocking(move || {
                    native_admin::check_effect(effect_check.as_ref())?;
                    login::login_startup(action, &control)
                })
                .await;
                match answer {
                    Ok(Ok(login)) => ControlResponse::LoginStartup { login },
                    Ok(Err(error)) => ControlResponse::Failure {
                        code: storage::failure_code(&error, login::UNAVAILABLE),
                    },
                    Err(_) => ControlResponse::Failure {
                        code: login::UNAVAILABLE.into(),
                    },
                }
            }
            // M24: folders only, off the async workers; a failure carries its
            // leading code (`folder_not_found`, `folder_link_not_followed`, …).
            ControlMethod::FolderBrowse {
                path,
                show_hidden,
                after,
            } => {
                let control = state.control_root.clone();
                let answer = tokio::task::spawn_blocking(move || {
                    native_admin::check_effect(effect_check.as_ref())?;
                    folders::browse(&control, path.as_deref(), show_hidden, after.as_deref())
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
            ControlMethod::WorkbenchRecordDisclosure { full_text } => {
                workbench_reads::policy(&state, full_text).await
            }
            // M3 under a window's W4 grant (selection authority §3.2).
            ControlMethod::ToolsCall {
                tool,
                arguments,
                selection: airk_core::service::ToolSelection::Window { window_id, lease },
                response_mode,
                usage_client,
                read_attempt,
            } => {
                let context = match captured_context
                    .map_or_else(|| tools_call::read_context(&tool, read_attempt), Ok)
                {
                    Ok(context) => context,
                    Err(error) => return Ok((tools_call::failed(&error), false)),
                };
                tools_call::window_response(
                    &state,
                    (window_id, lease),
                    tool,
                    arguments,
                    response_mode,
                    usage_client,
                    context,
                )
                .await
            }
            // U105: an open read (named indexes and sets, or a workspace
            // default), leased through the agent plane.
            ControlMethod::ToolsCall {
                tool,
                arguments,
                selection:
                    airk_core::service::ToolSelection::Open {
                        index_ids,
                        index_set_ids,
                        workspace,
                    },
                response_mode,
                usage_client,
                read_attempt,
            } => {
                let context = match captured_context
                    .map_or_else(|| tools_call::read_context(&tool, read_attempt), Ok)
                {
                    Ok(context) => context,
                    Err(error) => return Ok((tools_call::failed(&error), false)),
                };
                open_reads::response_with_context(
                    &state,
                    open_reads::OpenCall {
                        index_names: index_ids,
                        set_names: index_set_ids,
                        workspace,
                        configured_scope: None,
                        tool,
                        arguments,
                        mode: response_mode,
                        client: usage_client,
                    },
                    context,
                )
                .await
            }
            ControlMethod::ToolsCall {
                tool,
                arguments,
                selection,
                response_mode,
                usage_client,
                read_attempt,
            } => {
                let context = match captured_context
                    .map_or_else(|| tools_call::read_context(&tool, read_attempt), Ok)
                {
                    Ok(context) => context,
                    Err(error) => return Ok((tools_call::failed(&error), false)),
                };
                tools_call::response(
                    &state.control_root,
                    tool,
                    arguments,
                    selection,
                    response_mode,
                    usage_client,
                    context,
                )
                .await
            }
            ControlMethod::AgentHookCapabilities {} => ControlResponse::AgentHookCapabilities {
                instance: state.instance,
                command_result: agent_hooks::recording_receipts_enabled(&state),
            },
            ControlMethod::AgentHookPromptContext {
                cwd,
                profile,
                budget_ms,
            } => ControlResponse::AgentHookPromptContext {
                instance: state.instance,
                detectors: agent_hooks::prompt_context(&state, &cwd, profile.as_deref(), budget_ms)
                    .await,
            },
            // Client hook events (agent_assist decision A4): answered in the service, never failed.
            ControlMethod::AgentHook { event } => ControlResponse::AgentHook {
                reply: agent_hooks::event(&state, event).await,
            },
            ControlMethod::AgentHookReceipt { .. } => ControlResponse::Failure {
                code: "console_method_not_reviewed".into(),
            },
            ControlMethod::AgentSessions { .. } => ControlResponse::Failure {
                code: "workbench_trail_scope_required".into(),
            },
            ControlMethod::WorkbenchScoring { request } => {
                workbench_scoring::response(&state, request, effect_check.is_none())
            }
            ControlMethod::AgentSettings { section } => agent_hooks::settings_read(&section),
            ControlMethod::AgentSettingsApply { request } => {
                agent_hooks::settings_apply(&request, false)
            }
            ControlMethod::WorkbenchRecordsOwner { .. }
            | ControlMethod::WorkbenchPermissionApply { .. }
            | ControlMethod::AgentSettingsApplyOwner { .. } => ControlResponse::Failure {
                code: "settings_owner_required".into(),
            },
            method => state.management.request_guarded(method, effect_check).await,
        };
        if shutdown {
            state
                .draining
                .store(true, std::sync::atomic::Ordering::Release);
        }
        Ok((response, shutdown))
    })
}

/// Accepted shutdown belongs to the service, independently of reply delivery.
async fn update_resources(
    state: &Arc<State>,
    update: airk_supervisor::project_supervisor::ResourceUpdate,
) -> ControlResponse {
    #[cfg(feature = "local-inference")]
    let change = (state.arbiter.is_some()
        || cfg!(all(
            windows,
            target_arch = "x86_64",
            feature = "workbench-scoring-windows"
        )))
    .then(|| {
        let state = Arc::downgrade(state);
        let runtime = tokio::runtime::Handle::current();
        Arc::new(move |allowed| {
            let state = state.upgrade().context("service has stopped")?;
            #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
            state.scoring_runtime.settings_changed(allowed);
            if let Some(arbiter) = &state.arbiter {
                let _entered = runtime.enter();
                arbiter.set_gpu_allowed(allowed, &state.supervisor)?;
            }
            Ok(())
        }) as airk_supervisor::project_supervisor::GpuPolicyChange
    });
    #[cfg(not(feature = "local-inference"))]
    let change = None;
    let response = state.supervisor.update_resources(update, change).await;
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    if !workbench_scoring::configured_gpu_allowed(state) {
        state.scoring_runtime.settings_changed(false);
    }
    response
}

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

fn scoring_owner_control(method: &ControlMethod) -> bool {
    match method {
        ControlMethod::WorkbenchScoring { request } => request.owner_binding().is_some(),
        ControlMethod::AgentSettingsApply { request } => request.changes_workbench_scoring(),
        _ => false,
    }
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
                    | ControlMethod::WorkbenchPermissionApply { .. }
                    | ControlMethod::WorkbenchRegisterHelper { .. }
                    | ControlMethod::AgentSettingsApply { .. }
                    | ControlMethod::WorkbenchRecordsOwner { .. }
                    | ControlMethod::WorkbenchRecordDisclosure { .. }
            ) || scoring_owner_control(&method)
            {
                return Ok(ControlResponse::Failure {
                    code: "owner_control_required".into(),
                });
            }
            request_for_instance(&control, method, instance).await
        })
    })
}

pub async fn serve(root: &Path) -> Result<()> {
    serve_with_idle(root, None).await
}

/// Serve as an admitted private role (split step 3b.1e-2): once this instance
/// holds the single-instance lease, a predecessor's pending lifecycle record
/// is completed and an explicit start clears the saved Stop.
pub async fn serve_admitted(root: &Path, mode: airk_core::install_record::StartMode) -> Result<()> {
    serve_with_admission(root, None, Some(mode)).await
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
            error.context(
                "service_already_running: another AIRK service owns this control directory; use the running service (`airk runtime ensure`) instead of starting a second one",
            )
        } else {
            error
        }
    })
}

pub async fn serve_with_idle(root: &Path, idle_grace: Option<Duration>) -> Result<()> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if airk_process::user_folders::i4_fixture_root().is_none()
        && let Some(fixture) =
            std::env::var_os(airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV)
    {
        i4_fixture::admit_runtime(Path::new(&fixture), root)?;
    }
    serve_with_admission(root, idle_grace, None).await
}

/// Run the regular foreground service with its disposable I4 record pinned.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub async fn serve_i4_fixture(
    control: &Path,
    root: &Path,
    idle_grace: Option<Duration>,
) -> Result<()> {
    let _metadata = i4_fixture::admit(root, control)?;
    serve_with_idle(control, idle_grace).await
}

#[cfg(all(feature = "local-inference", feature = "test-support"))]
pub type EvaluationFactory = Box<
    dyn FnOnce(
            Arc<airk_store::service::ServiceLease>,
            airk_catalog_control::catalog_admission::NativeCatalogAdmission,
            Option<EvaluationRestartSettlement>,
        ) -> Result<EvaluationOwner>
        + Send,
>;
#[cfg(all(feature = "local-inference", feature = "test-support"))]
type EvaluationStartupGuard = Box<
    dyn FnOnce(&Arc<airk_store::service::ServiceLease>) -> Result<EvaluationRestartSettlement>
        + Send,
>;
enum OwnerFactory {
    Product,
    #[cfg(all(feature = "local-inference", feature = "test-support"))]
    Evaluation(EvaluationFactory, Option<EvaluationStartupGuard>),
}
/// Private native fixture only. Startup still acquires the actual single-instance
/// lease, baseline admission, catalog gate, workers and canonical transports.
#[cfg(all(feature = "local-inference", feature = "test-support"))]
pub async fn serve_evaluation_fixture(root: &Path, factory: EvaluationFactory) -> Result<()> {
    serve_owned(root, None, None, OwnerFactory::Evaluation(factory, None)).await
}
#[cfg(all(test, feature = "local-inference", feature = "test-support"))]
async fn serve_restarted_evaluation_fixture(
    root: &Path,
    factory: EvaluationFactory,
    guard: EvaluationStartupGuard,
) -> Result<()> {
    serve_owned(
        root,
        None,
        None,
        OwnerFactory::Evaluation(factory, Some(guard)),
    )
    .await
}
async fn serve_with_admission(
    root: &Path,
    idle_grace: Option<Duration>,
    admission: Option<airk_core::install_record::StartMode>,
) -> Result<()> {
    serve_owned(root, idle_grace, admission, OwnerFactory::Product).await
}
async fn serve_owned(
    root: &Path,
    idle_grace: Option<Duration>,
    admission: Option<airk_core::install_record::StartMode>,
    owner_factory: OwnerFactory,
) -> Result<()> {
    let setup_start_guard = crate::setup_role::start_gate(root)?;
    airk_host::install_layout::validate_control_root(root)?;
    airk_installer::runtime_install::require_baseline_service(root)?;
    local_ipc::prepare_root(root)?;
    let lease = acquire_single_instance(root)?;
    airk_host::install_layout::record_control_root(&lease)?;
    // An installed (admitted) start gives a control root without a catalog its
    // fresh Genesis first: before the lifecycle and stop checks open the
    // registry (Genesis fences ordinary admission until it settles, so an
    // interrupted one is only completed here) and before any supervisor, log
    // or registry actor starts. Development `serve` roots keep running
    // without one.
    let lease = if admission.is_some() {
        first_start::ensure_catalog(lease)?
    } else {
        lease
    };
    if let Some(mode) = admission {
        lifecycle::admit_start(root, mode)?;
    }
    if root.join("service-1.4.sqlite3").try_exists()? {
        match airk_store::service::registry::ServiceRegistry::open(root, new_instance_id()?) {
            Ok(registry) => ensure!(
                !registry.service_explicitly_stopped()?,
                "service_explicitly_stopped"
            ),
            Err(error)
                if error.is::<airk_store::service::registry::catalog::AdmissionPending>() =>
            {
                return Err(error);
            }
            // Preserve the existing diagnostic control path for other damaged or
            // unavailable registries. Pending upgrades must start no supervisors.
            Err(_) => {}
        }
    }
    let _ownership = Arc::new(lease);
    #[cfg(all(feature = "local-inference", feature = "test-support"))]
    let mut owner_factory = owner_factory;
    #[cfg(all(feature = "local-inference", feature = "test-support"))]
    let restart_settlement = if let OwnerFactory::Evaluation(_, guard) = &mut owner_factory {
        guard.take().map(|guard| guard(&_ownership)).transpose()?
    } else {
        None
    };
    _ownership.prepare_control_endpoint()?;
    local_ipc::prepare_control_endpoint(_ownership.root())?;
    let instance = new_instance_id()?;
    let (log, log_guard) = airk_host::service_logs::Log::start(root.canonicalize()?, instance);
    log.record(airk_core::service_logs::LogKind::ServiceStarted, None, None);
    let policy = Arc::new(Mutex::new(Broker::new(instance, BrokerLimits::service())?));
    let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
        root.canonicalize()?,
        instance,
        log.clone(),
    )?;
    // The Answer job table exists before any project owner can ask for it.
    let answer_jobs = answer_jobs::ServiceAnswerJobs::start()?;
    answer_jobs::install(&root.canonicalize()?, &answer_jobs);
    let supervisor = airk_supervisor::project_supervisor::Supervisor::start(
        root.canonicalize()?,
        instance,
        policy.clone(),
        sources.process_id.clone(),
        sources.telemetry_complete.clone(),
        log.clone(),
        _ownership.clone(),
        airk_supervisor::runtime_metadata::project_worker_hooks()
            .with_answer_jobs(answer_jobs::for_control),
    )?;
    let mut legacy_connections = false;
    let catalog_gate = match airk_store::service::registry::ServiceRegistry::open(root, instance) {
        Ok(registry) => {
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
                            Some(airk_catalog_control::catalog_admission::NativeCatalogAdmission::new(
                            instance,
                            catalog.namespace,
                            catalog.revision,
                            1,
                        )?)
                        }
                        _ => anyhow::bail!("catalog_authority_contract_unsupported"),
                    }
                }
            }
        }
        Err(error) if error.is::<airk_store::service::registry::catalog::AdmissionPending>() => {
            return Err(error);
        }
        Err(_) => None,
    };
    let catalog_binding = match catalog_gate.as_ref() {
        Some(gate) => {
            // This records the actual native owner before synchronous Attach.
            // It is not a predecessor-drain proof: Ready/listener still await
            // all exact worker/helper recovery and durable fence restoration.
            airk_store::service::registry::ServiceRegistry::open(root, instance)?
                .record_service_instance(&_ownership, instance)?;
            Some(crate::service_management::CatalogBinding {
                gate: gate.clone(),
                control: supervisor.catalog_control(gate.clone())?,
            })
        }
        None => None,
    };
    // The same attached port, for owner revocation of window grants.
    let selection_control = catalog_binding
        .as_ref()
        .map(|binding| binding.control.clone());
    let management = crate::service_management::Management::start_with_catalog(
        root.canonicalize()?,
        instance,
        sources.wake_handle(),
        log.clone(),
        _ownership.clone(),
        catalog_binding,
    )?;
    // Publish no control listener until native pending fences have been restored
    // by the accepted metadata owner and its strict Ready handshake completed.
    sources.set_missing_reporter(management.missing_reporter())?;
    let address = local_ipc::endpoint(root, "control")?;
    let mut listener = Listener::bind(&address)?;
    let plane = windows(instance, root.canonicalize()?, catalog_gate.clone());
    let catalog_gate_for_agents = catalog_gate.clone();
    // The A2 read runs in process; `State` is bound once it exists.
    let reader_state: Arc<std::sync::OnceLock<std::sync::Weak<State>>> =
        Arc::new(std::sync::OnceLock::new());
    let admin = airk_https::admin_plane::AdminPlane::new(
        admin_dispatch(root.canonicalize()?, instance),
        instance,
    )
    .with_scope_check(admin_scope_check(root.canonicalize()?));
    let log_catalog = root.canonicalize()?;
    let log_state = reader_state.clone();
    let admin = admin.with_scoped_log_reader(
        Arc::new(move |request, selection, grant, context| {
            let state = log_state.get().and_then(std::sync::Weak::upgrade);
            Box::pin(scoped_logs::read_selected(
                state, request, selection, grant, context,
            ))
        }),
        Arc::new(move || Box::pin(open_reads::listing_for_logs(log_catalog.clone()))),
    );
    let catalog_state = reader_state.clone();
    let admin = admin.with_browser_catalog(Arc::new(move || {
        let state = catalog_state.get().and_then(std::sync::Weak::upgrade);
        Box::pin(async move {
            let state = state.ok_or("service_draining")?;
            open_reads::listing(&state, true).await
        })
    }));
    let admin = admin
        .with_browser_workbench(browser_workbench::admin_handler(reader_state.clone()))
        .with_browser_event_source(browser_workbench::event_source(reader_state.clone()));
    let policy_state = reader_state.clone();
    let admin = admin.with_delivery_guard_factory(Arc::new(move |expected, context| {
        let state = policy_state
            .get()
            .and_then(std::sync::Weak::upgrade)
            .context("native policy service unavailable")?;
        arbiter::policy_delivery::factory(&state)(expected, context)
    }));
    let admin = match catalog_gate.clone() {
        Some(gate) => admin
            .with_selection_authority(admin_selection_authority(gate, selection_control.clone()))
            .with_selection_reader(admin_selection_reader(reader_state.clone())),
        None => admin,
    };
    let arbiter: Option<arbiter::Owner> = match owner_factory {
        // Product scoring has its own owner and never opens predecessor
        // profile configuration, assets, or runtime state.
        OwnerFactory::Product => None,
        #[cfg(all(feature = "local-inference", feature = "test-support"))]
        OwnerFactory::Evaluation(factory, _) => {
            let gate = catalog_gate.clone().ok_or_else(|| {
                anyhow::anyhow!("private evaluation requires the actual activated native catalog")
            })?;
            let owner = factory(_ownership.clone(), gate.clone(), restart_settlement)?;
            Some(owner.into_owner_for(&_ownership, &gate)?)
        }
    };
    let arbiter = arbiter
        .map(|owner| owner.with_source_diagnostics(log.clone()))
        .transpose()?;
    let state = Arc::new(State {
        draining: std::sync::atomic::AtomicBool::new(false),
        #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
        scoring_acquisition: Arc::default(),
        #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
        scoring_runtime: Default::default(),
        arbiter,
        http: std::sync::OnceLock::new(),
        checkpoint: Arc::new(checkpoint::Coordinator::new(root)?),
        control_root: root.canonicalize()?,
        instance,
        policy: policy.clone(),
        started: Instant::now(),
        last_client_activity: Mutex::new(Instant::now()),
        user: local_ipc::current_user()?,
        executable_sha256: airk_host::runtime_pair::current_executable_sha256()?,
        runtime_sha256: airk_installer::runtime_install::installed_identity(
            &std::env::current_exe()?,
        )?,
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
        windows: Mutex::new(plane),
        selection_control,
        admin: Arc::new(admin),
        agents: Mutex::new(agents(instance, catalog_gate_for_agents)),
        agent_hooks: Mutex::new(agent_hooks::Hooks::default()),
        workbench_reads: crate::workbench_records::reads::Owner::new()?,
        browser_workbench: browser_workbench::Registry::default(),
        record_transfer_reviews: record_transfer::Reviews::default(),
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        recording: std::sync::OnceLock::new(),
        _answer_jobs: answer_jobs,
    });
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let _recording = recording::Recording::start(&state).ok();
    agent_hooks::install_settings(&state.control_root);
    #[cfg(feature = "local-inference")]
    if let Some(owner) = &state.arbiter {
        let allowed = matches!(state.supervisor.resource_status(),
            ControlResponse::Resources { observation, configuration_error: false, .. }
            if observation.configuration.allow_gpu);
        owner.set_gpu_allowed(allowed, &state.supervisor)?;
    }
    let _ = reader_state.set(Arc::downgrade(&state));
    #[cfg(feature = "local-inference")]
    if let Some(owner) = &state.arbiter {
        owner.restore_verified(&state.supervisor).await?;
    }
    let mut http_task = if let Some((owner, task)) = http::Owner::start(&state, _ownership.clone())?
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
    loop {
        tokio::select! {
            _ = http_maintenance.tick(), if http_task.is_some() => {
                if let Some(owner) = state.http.get() {
                    let owner = owner.clone();
                    tokio::task::spawn_blocking(move || owner.refresh()).await??;
                }
            },
            outcome = async { http_task.as_mut().expect("guarded HTTP task").await }, if http_task.is_some() => {
                outcome??;
                anyhow::bail!("HTTP owner exited before service shutdown");
            },
            stream = async {
                #[cfg(windows)]
                { listener.accept_observed().await }
                #[cfg(not(windows))]
                { listener.accept().await }
            } => {
                let stream = match stream {
                    Ok(stream) => stream,
                    Err(error) if error.downcast_ref::<local_ipc::PeerRejected>().is_some() => {
                        log.record(airk_core::service_logs::LogKind::PeerRejected,None,None);continue;
                    },
                    Err(error) => return Err(error),
                };
                #[cfg(windows)]
                let (stream, peer) = stream;
                if let Ok(permit) = admission.clone().try_acquire_owned() {
                    let state = state.clone();
                    let connection_log=log.clone();
                    connections.spawn(async move { let _permit = permit;
                        let result=connection(stream, state, #[cfg(windows)] peer).await;
                        if result.is_err(){connection_log.record(airk_core::service_logs::LogKind::ConnectionFailed,None,None);}
                        result
                    });
                } else {log.record(airk_core::service_logs::LogKind::ControlCapacity,None,None);}
            },
            _ = agent_sweep.tick() => {
                let dropped = state.agents.lock().map(|mut agents| agents.sweep());
                if let Ok(dropped) = dropped {
                    revoke_agent_dropped(&state, dropped);
                }
            },
            _ = state.shutdown.notified() => {log.record(airk_core::service_logs::LogKind::ShutdownRequested,None,None);break},
            _ = idle_tick.tick(), if idle_grace.is_some() => {
                if state.checkpoint.has_active_requests() || !state.management.can_idle_exit() || !state.supervisor.can_idle_exit() || !state.sources.can_idle_exit() {
                    if let Ok(mut activity)=state.last_client_activity.lock() { *activity=Instant::now(); }
                    continue;
                }
                if state.management.can_idle_exit() && state.supervisor.can_idle_exit() && state.sources.can_idle_exit() && connections.is_empty() && !workbench_scoring::busy(&state)
                    && state.last_client_activity.lock().is_ok_and(|activity| activity.elapsed() >= idle_grace.unwrap_or(Duration::MAX)) {
                    log.record(airk_core::service_logs::LogKind::IdleExit,None,None);
                    break;
                }
            },
            signal = tokio::signal::ctrl_c() => { signal?; log.record(airk_core::service_logs::LogKind::SignalExit,None,None);break; },
            _ = connections.join_next(), if !connections.is_empty() => {},
        }
    }
    #[cfg(feature = "local-inference")]
    let arbiter_shutdown = state
        .arbiter
        .as_ref()
        .map(|owner| owner.begin_shutdown(Instant::now() + stop_budget::ARBITER_SHUTDOWN));
    state
        .draining
        .store(true, std::sync::atomic::Ordering::Release);
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    {
        state.scoring_acquisition.close().await;
        state.scoring_runtime.close().await;
    }
    state.browser_workbench.close();
    if let Some(owner) = state.http.get() {
        owner.stop()?;
    }
    if let Some(task) = http_task {
        task.await??;
    }
    // All handlers have finite read/write deadlines and hold no project publication state.
    let _ = tokio::time::timeout(stop_budget::CONNECTION_DRAIN, async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    connections.shutdown().await;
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
    #[cfg(feature = "local-inference")]
    if let (Some(owner), Some(shutdown)) = (&state.arbiter, arbiter_shutdown) {
        // Original shared cutoff includes ingress/connection waits. Queue
        // acceptance and dropping State/runtime never prove native settlement.
        owner.shutdown(shutdown).await?;
    }
    let accepted = state
        .lifecycle
        .lock()
        .map_err(|_| anyhow::anyhow!("lifecycle state unavailable"))?
        .take();
    drop(state);
    // Supervisors and workers have drained: the accepted record advances.
    if let Some(record) = accepted {
        lifecycle::finish_drain(root, &record)?;
    }
    log.record(airk_core::service_logs::LogKind::ServiceStopped, None, None);
    drop(log_guard);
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

#[cfg(all(test, feature = "local-inference", feature = "test-support"))]
mod evaluation_fixture_tests;

#[cfg(all(test, feature = "local-inference", feature = "test-support"))]
mod public_arbiter_journey_tests;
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
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn web_forwarder_rejects_record_policy_before_opening_owner_pipe() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let forward = admin_dispatch(
            temp.path().join("unavailable-owner-control"),
            Incarnation::from_bytes([15; 16]),
        );
        let denied = forward(ControlMethod::WorkbenchRecordDisclosure {
            full_text: Some(true),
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
            let outcome = deliver_native_read(&mut writer, &gate, async { Ok(result) }).await;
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
        let (started, ready) = tokio::sync::oneshot::channel();
        let (complete, released) = tokio::sync::oneshot::channel();
        let (mut reader, mut writer) = tokio::io::duplex(16);
        let owner = gate.clone();
        let writing = tokio::spawn(async move {
            // The producer is controlled fixture work; the outer handler seam,
            // native ticket, framing and byte transport are production code.
            let outcome = deliver_native_read(&mut writer, &owner, async {
                let _ = started.send(());
                released.await?;
                Ok(serde_json::json!({"forbidden":"old worker result"}))
            })
            .await;
            drop(writer);
            outcome
        });
        ready.await?;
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
            let outcome = deliver_native_read(&mut writer, &owner, async {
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
        let fallback = deliver_native_read(&mut writer, &gate, async {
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
            Box::new(|_| Incarnation::from_bytes([0xa0; 16])),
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
    /// the retryable `catalog_connection_busy`, never a scope refusal.
    #[test]
    fn begin_side_catalog_admission_pending_is_the_busy_code() {
        let error =
            anyhow::Error::new(airk_catalog_control::catalog_admission::CatalogAdmissionPending)
                .context("connection admission");
        assert_eq!(
            connection_failure_code(&error, "scoped_connection_unavailable"),
            "catalog_connection_busy"
        );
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

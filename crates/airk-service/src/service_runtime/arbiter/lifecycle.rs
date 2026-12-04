// SPDX-License-Identifier: Apache-2.0
//! Explicit model lifecycle. Source reads never start this owner or acquire assets.
use super::*;
use airk_core::identity::Sha256Digest;
use airk_inference::inference_engine::pool::arbiter::Handle;
use airk_store::service::arbiter_assets::Phase;
use airk_supervisor::project_supervisor::Supervisor;
use tokio_util::sync::CancellationToken;

#[cfg(all(test, feature = "test-support"))]
pub(in crate::service_runtime) mod acquisition_fixture;

pub(super) struct State {
    pub(super) serial: u64,
    pub(super) device_tasks: usize,
    pub(super) accepted_configure_revision: u64,
    pub(super) busy: bool,
    pub(super) stopping: bool,
    pub(super) settled: Arc<tokio::sync::Notify>,
    pub(super) charges: Vec<(
        Sha256Digest,
        airk_kernel::service_resources::OptionalRelease,
    )>,
    pub(super) profile: Option<Sha256Digest>,
    pub(super) phase: Availability,
    pub(super) reason: String,
    pub(super) cancel: CancellationToken,
    pub(super) handle: Option<Handle>,
    pub(super) source_log: Option<airk_host::service_logs::Log>,
    #[cfg(all(
        windows,
        target_arch = "x86_64",
        feature = "test-support",
        feature = "gpu-cuda"
    ))]
    /// This stage's private CUDA evaluation entries keyed by profile manifest:
    /// at most one per model (the Arbiter for Context, one Focus for
    /// Focus), all bound to the same lease and gate. Only the selected entry is
    /// ever resident; a switch releases the old one first.
    pub(super) private_gpu:
        std::collections::BTreeMap<Sha256Digest, Arc<super::evaluation::CudaAnswerEvaluation>>,
    #[cfg(all(test, feature = "test-support"))]
    pub(super) warm_observer: Option<super::warm_observer::Observer>,
    /// Idle unload state (plan 12.5).
    pub(super) idle: super::idle::Idle,
}
impl State {
    fn has_private_cuda_assets(&self, manifest: Sha256Digest) -> bool {
        #[cfg(all(
            windows,
            target_arch = "x86_64",
            feature = "test-support",
            feature = "gpu-cuda"
        ))]
        {
            self.private_gpu.contains_key(&manifest)
        }
        #[cfg(not(all(
            windows,
            target_arch = "x86_64",
            feature = "test-support",
            feature = "gpu-cuda"
        )))]
        {
            let _ = manifest;
            false
        }
    }
}
impl Default for State {
    fn default() -> Self {
        Self {
            serial: 0,
            device_tasks: 0,
            accepted_configure_revision: 0,
            busy: false,
            stopping: false,
            settled: Arc::new(tokio::sync::Notify::new()),
            charges: Vec::new(),
            profile: None,
            phase: Availability::Disabled,
            reason: String::new(),
            cancel: CancellationToken::new(),
            handle: None,
            source_log: None,
            #[cfg(all(
                windows,
                target_arch = "x86_64",
                feature = "test-support",
                feature = "gpu-cuda"
            ))]
            private_gpu: std::collections::BTreeMap::new(),
            #[cfg(all(test, feature = "test-support"))]
            warm_observer: None,
            idle: super::idle::Idle::default(),
        }
    }
}
/// Availability reasons for a compiled unqualified local-test profile start with
/// this note so no surface presents it as release-qualified.
const LOCAL_TEST_NOTE: &str = "Unqualified local test profile (not release-qualified).";

pub(super) fn phase(
    shared: &Arc<Mutex<State>>,
    serial: u64,
    value: Availability,
    reason: &str,
) -> Result<()> {
    let mut state = shared
        .lock()
        .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?;
    ensure!(
        state.serial == serial,
        "Arbiter lifecycle operation superseded"
    );
    ensure!(
        value != Availability::Ready || !state.cancel.is_cancelled(),
        "Arbiter activation was canceled"
    );
    state.phase = value;
    state.reason = bounded_reason(reason);
    Ok(())
}
pub(super) fn start(
    shared: &Arc<Mutex<State>>,
    profile: Sha256Digest,
    effect_check: Option<&airk_https::admin_plane::NativeDispatchCheck>,
) -> Result<(u64, CancellationToken)> {
    start_checked(shared, profile, effect_check, || Ok(()))
}
pub(super) fn start_checked(
    shared: &Arc<Mutex<State>>,
    profile: Sha256Digest,
    effect_check: Option<&airk_https::admin_plane::NativeDispatchCheck>,
    admit: impl FnOnce() -> Result<()>,
) -> Result<(u64, CancellationToken)> {
    let mut state = shared
        .lock()
        .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?;
    ensure!(!state.stopping, "Arbiter lifecycle is stopping");
    ensure!(
        !state.busy,
        "Arbiter lifecycle operation remains active; cancel or wait for its original result"
    );
    super::super::native_admin::check_effect(effect_check)?;
    admit()?;
    state.serial = state
        .serial
        .checked_add(1)
        .context("Arbiter lifecycle revision exhausted")?;
    state.busy = true;
    state.profile = Some(profile);
    state.phase = Availability::Requested;
    state.reason = "Explicit Arbiter operation accepted.".into();
    state.cancel = CancellationToken::new();
    Ok((state.serial, state.cancel.clone()))
}
pub(super) fn complete(shared: &Arc<Mutex<State>>, serial: u64, result: &Result<()>) {
    if let Ok(mut state) = shared.lock()
        && state.serial == serial
    {
        state.busy = false;
        if let Err(error) = result {
            state.phase = if state.phase == Availability::Draining {
                Availability::Draining
            } else if state.cancel.is_cancelled() {
                Availability::Requested
            } else {
                Availability::Failed
            };
            state.reason = bounded_reason(user_failure_reason(error));
        }
        state.settled.notify_waiters();
    }
}
/// Final user-facing reason for a failed operation. A source-class download
/// failure or an expired part deadline gets a fixed message with a retry note;
/// the underlying chain (which may carry transport detail) is never shown.
pub(super) fn user_failure_reason(error: &anyhow::Error) -> String {
    match error.downcast_ref::<super::download::Failure>() {
        Some(super::download::Failure::Source(_) | super::download::Failure::Integrity(_)) => {
            "The model download failed because the download source is unavailable or returned an unexpected response. Nothing was enabled. Try again later. Partially downloaded data is kept; use Remove to reclaim its disk space before retrying.".into()
        }
        Some(super::download::Failure::Deadline) => {
            "The model download did not finish before its deadline. Nothing was enabled. Try again later. Partially downloaded data is kept; use Remove to reclaim its disk space before retrying.".into()
        }
        _ => format!("{error:#}"),
    }
}
pub(super) fn cancel_current(state: &mut State) {
    if state.busy {
        state.cancel.cancel();
        // A download/import has no native completion barrier. The actual
        // warm/remove owner sets Draining when it starts a native release;
        // cancellation must retain that already-owned unknown outcome.
        if state.phase != Availability::Draining {
            state.phase = Availability::Requested;
        }
        state.reason = "Cancellation requested; the original operation must settle. Actual native drains retain their owned completion proof.".into();
    }
}
pub(super) async fn remember_charge(
    shared: &Arc<Mutex<State>>,
    manifest: Sha256Digest,
    charge: airk_kernel::service_resources::OptionalRelease,
) -> Result<()> {
    std::future::poll_fn(|cx| {
        let mut state = match shared.lock() {
            Ok(state) => state,
            Err(_) => {
                return std::task::Poll::Ready(Err(anyhow::anyhow!(
                    "Arbiter lifecycle unavailable"
                )));
            }
        };
        if state.stopping {
            return std::task::Poll::Ready(Err(anyhow::anyhow!("Arbiter lifecycle is stopping")));
        }
        state.charges.retain(|(_, known)| {
            let mut observed = known.wait();
            // A completed successful observation is the only pruning proof.
            !matches!(
                std::future::Future::poll(std::pin::Pin::new(&mut observed), cx),
                std::task::Poll::Ready(Ok(()))
            )
        });
        if let Some((current, _)) = state
            .charges
            .iter_mut()
            .find(|(_, known)| known.same_charge(&charge))
        {
            // One runtime-init charge can transfer to the actual selected warm.
            // Update its target association without adding/releasing an observer.
            *current = manifest;
            return std::task::Poll::Ready(Ok(()));
        }
        if state.charges.len() >= airk_kernel::service_resources::MAX_OPTIONAL_RESERVATIONS {
            return std::task::Poll::Ready(Err(anyhow::anyhow!(
                "Actual optional charge observation capacity remains occupied"
            )));
        }
        state.charges.push((manifest, charge.clone()));
        std::task::Poll::Ready(Ok(()))
    })
    .await
}

pub(super) async fn release_actual(
    handle: &Handle,
    manifest: Sha256Digest,
    release: airk_kernel::service_resources::OptionalRelease,
    deadline: Instant,
) -> Result<()> {
    // A drain after failure or cancellation always runs to its observed end.
    super::release::release_then(
        &super::release::NativeRelease {
            handle,
            charge: release,
        },
        manifest,
        deadline,
        &CancellationToken::new(),
        async { Ok(()) },
    )
    .await
}
/// A refused restore may mark the stage Failed only if no operation claimed
/// or changed the lifecycle since the restore began.
fn restore_failure_applies(current_serial: u64, started_serial: u64, busy: bool) -> bool {
    current_serial == started_serial && !busy
}

/// Private entries a GPU-use revocation releases: every entry the native owner
/// holds active or warming, and the selected entry while its operation runs.
#[cfg(any(
    test,
    all(
        windows,
        target_arch = "x86_64",
        feature = "test-support",
        feature = "gpu-cuda"
    )
))]
pub(super) fn private_release_targets(
    entries: impl IntoIterator<Item = Sha256Digest>,
    active: Option<Sha256Digest>,
    warming: Option<Sha256Digest>,
    selected_in_progress: Option<Sha256Digest>,
) -> Vec<Sha256Digest> {
    let mut targets: Vec<_> = entries
        .into_iter()
        .filter(|manifest| {
            active == Some(*manifest)
                || warming == Some(*manifest)
                || selected_in_progress == Some(*manifest)
        })
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

impl StageOwner {
    pub(super) fn bind_source_diagnostics(&self, log: airk_host::service_logs::Log) -> Result<()> {
        self.lifecycle
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?
            .source_log = Some(log);
        Ok(())
    }
    pub(super) fn status(&self) -> Result<StageStatus> {
        let configuration = self.configuration()?;
        let catalog = self.profile_descriptions()?;
        let state = self
            .lifecycle
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?;
        let observation = state
            .handle
            .as_ref()
            .map(|handle| handle.observation_for(self.stage))
            .transpose()?;
        let active = observation.as_ref().and_then(|value| value.active_profile);
        let native_revision_matches = observation
            .as_ref()
            .is_some_and(|value| value.configuration_revision == Some(configuration.revision));
        let mut profiles = Vec::new();
        for model in stage_models(self.stage) {
            let profile = catalog
                .iter()
                .filter(|profile| profile.model == model)
                .find(|profile| {
                    Some(profile.manifest) == configuration.stage(self.stage).selected_profile
                })
                .or_else(|| catalog.iter().find(|profile| profile.model == model));
            let row = if let Some(profile) = profile {
                let admission = self.execution_profile(profile.manifest);
                let fit = profile.cpu_fit.clone().unwrap_or_default();
                let fit_reason = match &profile.cpu_fit {
                    Some(fit) => format!(
                        "Declared optional CPU tier: at least {} usable physical cores; intra-op {}, inter-op {}, sequential {}, spinning {}.",
                        fit.minimum_physical_cores,
                        fit.intra_threads,
                        fit.inter_threads,
                        fit.sequential,
                        fit.spinning
                    ),
                    None => {
                        "No CPU execution tier is declared; no measured CPU fit is claimed.".into()
                    }
                };
                let physical_fit = airk_process::cpu_fit::usable_physical_cores();
                let (availability, reason) = if let Err(error) = admission {
                    (
                        Availability::Unqualified,
                        format!("Native profile admission refused: {error:#}."),
                    )
                } else if !physical_fit
                    .as_ref()
                    .is_some_and(|cores| *cores >= fit.minimum_physical_cores)
                {
                    (
                        Availability::UnsupportedSystem,
                        match physical_fit {
                            Some(cores) => format!(
                                "Native physical-core fit refused: {cores} usable physical cores observed."
                            ),
                            None => {
                                "Native usable physical-core observation is unavailable.".into()
                            }
                        },
                    )
                } else if state.profile == Some(profile.manifest)
                    && (state.busy
                        || matches!(state.phase, Availability::Failed | Availability::Draining))
                {
                    (state.phase, state.reason.clone())
                } else if active == Some(profile.manifest)
                    && native_revision_matches
                    && configuration.stage(self.stage).enabled
                    && configuration.stage(self.stage).selected_profile == Some(profile.manifest)
                {
                    (
                        Availability::Ready,
                        "Verified native profile is resident.".into(),
                    )
                } else if active == Some(profile.manifest) {
                    (Availability::Requested,"Previous native session is retained but is not admitted for the current enabled selection.".into())
                } else if state.has_private_cuda_assets(profile.manifest) {
                    (
                        Availability::Requested,
                        "Verified read-only private CUDA assets are retained for the exact graph-bound fixture.".into(),
                    )
                } else if self.catalog_only_held(profile.manifest)? {
                    (
                        Availability::Requested,
                        "Authenticated read-only private catalog-only assets are held for this evaluation lease.".into(),
                    )
                } else {
                    match self.assets.phase(profile)?{Some(Phase::Ready)=>(Availability::Requested,"Completed provisioning receipt retained; native activation requires re-verification and the selected enabled choice.".into()),Some(Phase::Downloading)|Some(Phase::Failed)|Some(Phase::Canceled)=>(Availability::Failed,"Asset acquisition did not complete. Use a new explicit Provision or verified local Import; Recover does not download.".into()),Some(Phase::Removing)=>(Availability::Failed,"An unfinished asset removal requires local Recover; no download was resumed.".into()),_=>(Availability::MissingAssets,"Explicit provisioning is required.".into())}
                };
                ProfileStatus {
                    cpu_fit: profile.cpu_fit.clone(),
                    qualified_targets: profile.qualified_targets.clone(),
                    model,
                    profile: Some(profile.manifest),
                    availability,
                    reason: bounded_reason(
                        if airk_retrieval::arbiter::runtime::is_local_test_profile(profile) {
                            format!("{LOCAL_TEST_NOTE} {reason} {fit_reason}")
                        } else {
                            format!("{reason} {fit_reason}")
                        },
                    ),
                    tasks: profile.tasks.clone(),
                    download_bytes: Some(profile.assets.iter().try_fold(
                        0_u64,
                        |total, asset| {
                            total
                                .checked_add(asset.bytes)
                                .context("Arbiter asset total overflow")
                        },
                    )?),
                    memory_reservation_bytes: Some(profile.memory_reservation_bytes),
                }
            } else {
                ProfileStatus {
                    cpu_fit: None,
                    qualified_targets: vec![],
                    model,
                    profile: None,
                    availability: Availability::Unqualified,
                    reason: "No release-qualified compiled profile is available for this choice."
                        .into(),
                    tasks: Default::default(),
                    download_bytes: None,
                    memory_reservation_bytes: None,
                }
            };
            profiles.push(row);
        }
        let selected = configuration.stage(self.stage).selected_profile;
        let (availability, reason) = if !configuration.stage(self.stage).enabled {
            if observation.as_ref().is_some_and(|value| {
                value.active_profile.is_some()
                    || value.warming_profile.is_some()
                    || value.running > 0
            }) {
                (
                    Availability::Draining,
                    "Disabled Arbiter native work remains draining.".into(),
                )
            } else {
                (
                    Availability::Disabled,
                    if state.reason.is_empty() {
                        "Optional local Arbiter is disabled.".into()
                    } else {
                        format!("Optional local Arbiter is disabled. {}", state.reason)
                    },
                )
            }
        } else if state.phase == Availability::Draining
            && state.profile == selected
            && observation.as_ref().is_some_and(|value| {
                value.active_profile == selected || value.warming_profile == selected
            })
        {
            (Availability::Draining, state.reason.clone())
        } else if active == selected && selected.is_some() && native_revision_matches {
            let local_test = profiles
                .iter()
                .find(|row| row.profile == selected)
                .is_some_and(|row| row.reason.starts_with(LOCAL_TEST_NOTE));
            (
                Availability::Ready,
                if local_test {
                    format!("{LOCAL_TEST_NOTE} Selected profile is active.")
                } else {
                    "Selected qualified Arbiter profile is active.".into()
                },
            )
        } else {
            profiles
                .iter()
                .find(|row| row.profile == selected)
                .map(|row| (row.availability, row.reason.clone()))
                .unwrap_or((
                    Availability::Unqualified,
                    "Selected profile is absent from the qualified native catalog.".into(),
                ))
        };
        #[cfg(feature = "test-support")]
        let reason = if self.evaluation.is_some() {
            for row in &mut profiles {
                row.reason = bounded_reason(format!(
                    "Private evaluation only; candidate is not release-qualified. {}",
                    row.reason
                ));
            }
            format!("Private evaluation only; candidate is not release-qualified. {reason}")
        } else {
            reason
        };
        ensure!(
            self.configuration()? == configuration,
            "Arbiter status configuration changed before delivery"
        );
        Ok(StageStatus {
            selected_profile: selected,
            active_profile: active,
            availability,
            reason: bounded_reason(reason),
            queued: observation.as_ref().map_or(0, |value| value.queued),
            running: observation.as_ref().map_or(0, |value| value.running),
            profiles,
        })
    }
    /// Counts one model call of this stage for the idle rule (plan 12.5). The
    /// first call after an idle unload starts the reload and is answered at
    /// once from the current, not yet Ready, stage: it never waits for the
    /// reload and so never times out because of it.
    pub(super) async fn begin_model_use(
        &self,
        supervisor: &Supervisor,
    ) -> Result<super::idle::UseGuard> {
        let settings = airk_core::agent_assist::settings::current();
        let wanted = Some(Duration::from_secs(settings.model_idle_unload_seconds));
        let current = self.lifecycle.lock().ok().map(|life| life.idle.timeout);
        // The private evaluation sets its own idle time; the setting does not override it.
        #[cfg(feature = "test-support")]
        let current = current.filter(|_| self.evaluation.is_none());
        if current.is_some_and(|timeout| timeout != wanted) {
            let _ = self.set_idle_unload(wanted);
        }
        let start = super::idle::begin_use(&self.lifecycle)?;
        // `model.loadWhenCold` off: an unloaded stage stays unloaded until a later call allows it.
        if let Some(manifest) = start.reload
            && !settings.model_load_when_cold
        {
            super::idle::restore_marker(&self.lifecycle, manifest);
            return Ok(start.guard);
        }
        if let Some(manifest) = start.reload {
            let serial = self
                .lifecycle
                .lock()
                .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?
                .serial;
            if let Err(error) = self.reload_after_idle(supervisor).await {
                // A refused reload (for example, a Configure claimed the
                // lifecycle first) keeps the marker for the next call.
                super::idle::restore_marker(&self.lifecycle, manifest);
                self.record_restore_failure(serial, &error);
            }
        }
        Ok(start.guard)
    }
    /// Sets this stage's idle unload time; `None` or zero never unloads. The private evaluation
    /// sets it, and every model use applies `model.idleUnloadSeconds` (decision A14).
    pub(super) fn set_idle_unload(&self, timeout: Option<Duration>) -> Result<()> {
        self.lifecycle
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?
            .idle
            .timeout = timeout;
        super::idle::ensure_watch(&self.lifecycle);
        Ok(())
    }
    /// Records a refused restore as Failed only when no other operation has
    /// claimed or changed the lifecycle since the restore began; otherwise
    /// that operation owns the phase and its reason.
    fn record_restore_failure(&self, serial: u64, error: &anyhow::Error) {
        let mut state = self
            .lifecycle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if restore_failure_applies(state.serial, serial, state.busy) {
            state.phase = Availability::Failed;
            state.reason = bounded_reason(format!(
                "Optional Arbiter restore refused; ordinary service remains available: {error:#}"
            ));
        }
    }
}
pub(super) struct StageShutdown {
    native: Option<NativeShutdown>,
    charges: Vec<airk_kernel::service_resources::OptionalRelease>,
    capture_error: Option<anyhow::Error>,
}
struct NativeShutdown {
    handle: Handle,
    stage: Stage,
    targets: Vec<Sha256Digest>,
}
fn shutdown_targets(
    latest: Option<Sha256Digest>,
    active: Option<Sha256Digest>,
    warming: Option<Sha256Digest>,
) -> Vec<Sha256Digest> {
    let mut targets = [latest, active, warming]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    targets.sort();
    targets.dedup();
    targets
}
fn shutdown_observation_live(deadline: Instant) -> Result<()> {
    ensure!(
        tokio::time::Instant::now() < tokio::time::Instant::from_std(deadline),
        "Original Arbiter shutdown observation cutoff expired; actual work remains owned"
    );
    Ok(())
}
fn begin_shutdown(shared: &Arc<Mutex<State>>, stage: Stage) -> Result<StageShutdown> {
    let (handle, latest, known_targets, mut charges, may_have_native) = {
        let mut state = shared
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?;
        state.stopping = true;
        (
            state.handle.clone(),
            state.profile,
            state
                .charges
                .iter()
                .map(|(manifest, _)| *manifest)
                .collect::<Vec<_>>(),
            state
                .charges
                .iter()
                .map(|(_, charge)| charge.clone())
                .collect::<Vec<_>>(),
            matches!(
                state.phase,
                Availability::Ready | Availability::Warming | Availability::Draining
            ),
        )
    };
    let mut capture_error = None;
    let mut native = None;
    if let Some(handle) = handle {
        match handle.observation_for(stage) {
            Ok(observed) => {
                let mut targets =
                    shutdown_targets(latest, observed.active_profile, observed.warming_profile);
                targets.extend(known_targets.iter().copied());
                targets.sort();
                targets.dedup();
                if let Some(active) = observed.active_profile {
                    // Capture the ACTUAL resident, including retained rollback,
                    // before release enqueue can revoke resident admission.
                    match handle.resident(active) {
                        Ok(resident) => charges.push(resident.reservation().release_observer()),
                        Err(error) if !known_targets.contains(&active) => {
                            capture_error = Some(error.context(
                                "Actual resident charge unavailable before shutdown release",
                            ))
                        }
                        Err(_) => {} // Original authentic observer already owns this release proof.
                    }
                }
                if observed
                    .warming_profile
                    .is_some_and(|warming| !known_targets.contains(&warming))
                {
                    capture_error = Some(anyhow::anyhow!(
                        "Native warm has no original charge observation owner"
                    ));
                }
                native = Some(NativeShutdown {
                    handle,
                    stage,
                    targets,
                });
            }
            Err(error) => {
                capture_error =
                    Some(error.context("Actual native stage observation unavailable at shutdown"))
            }
        }
    }
    // Cancellation comes AFTER capturing any actual resident charge observer.
    // A stopping fence already prevents restoration and future admission.
    {
        let mut state = shared
            .lock()
            .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?;
        cancel_current(&mut state);
        state.cancel.cancel();
    }
    if let Some(native) = &native {
        for target in &native.targets {
            if let Err(error) = native.handle.release_profile(*target) {
                capture_error = Some(error.context("Native shutdown release was not accepted"));
            }
        }
    }
    if may_have_native && charges.is_empty() {
        capture_error = Some(anyhow::anyhow!(
            "Actual native charge release has no retained observation proof"
        ));
    }
    Ok(StageShutdown {
        native,
        charges,
        capture_error,
    })
}

async fn wait_for_settlement(shared: &Arc<Mutex<State>>, deadline: Instant) -> Result<()> {
    let settled = shared
        .lock()
        .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?
        .settled
        .clone();
    loop {
        shutdown_observation_live(deadline)?;
        let observation = settled.notified();
        tokio::pin!(observation);
        // Register before checking state, including completion before first poll.
        observation.as_mut().enable();
        {
            let state = shared
                .lock()
                .map_err(|_| anyhow::anyhow!("Arbiter lifecycle unavailable"))?;
            ensure!(state.stopping, "Arbiter shutdown was not fenced");
            if !state.busy && state.device_tasks == 0 {
                return Ok(());
            }
        }
        tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), observation)
            .await
            .context(
                "Original Arbiter shutdown cutoff expired before actual lifecycle settlement",
            )?;
    }
}
async fn wait_shutdown_charges(
    charges: Vec<airk_kernel::service_resources::OptionalRelease>,
    deadline: Instant,
) -> Result<()> {
    for charge in charges {
        shutdown_observation_live(deadline)?;
        tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), charge.wait())
            .await
            .context("Original Arbiter shutdown cutoff expired before actual charge release")??;
        shutdown_observation_live(deadline)?;
    }
    Ok(())
}
async fn finish_shutdown(
    shared: &Arc<Mutex<State>>,
    shutdown: StageShutdown,
    deadline: Instant,
) -> Result<()> {
    let StageShutdown {
        native,
        charges,
        capture_error,
    } = shutdown;
    wait_for_settlement(shared, deadline).await?;
    if let Some(error) = capture_error {
        return Err(error);
    }
    if let Some(native) = &native {
        for target in &native.targets {
            shutdown_observation_live(deadline)?;
            native
                .handle
                .wait_profile_released(*target, deadline)
                .await?;
        }
    }
    wait_shutdown_charges(charges, deadline).await?;
    if let Some(native) = native {
        let actual = native.handle.observation_for(native.stage)?;
        ensure!(
            actual.active_profile.is_none()
                && actual.warming_profile.is_none()
                && actual.queued == 0
                && actual.running == 0,
            "Actual native stage work remains after shutdown release observations"
        );
    }
    shutdown_observation_live(deadline)
}

impl StageOwner {
    pub(super) fn begin_shutdown(&self) -> Result<StageShutdown> {
        begin_shutdown(&self.lifecycle, self.stage)
    }
    pub(super) async fn finish_shutdown(
        &self,
        shutdown: StageShutdown,
        deadline: Instant,
    ) -> Result<()> {
        finish_shutdown(&self.lifecycle, shutdown, deadline).await
    }
}

#[cfg(test)]
mod shutdown_tests;

impl Drop for StageOwner {
    fn drop(&mut self) {
        if let Ok(state) = self.lifecycle.lock() {
            state.cancel.cancel();
            if let (Some(handle), Some(profile)) = (&state.handle, state.profile) {
                let _ = handle.release_profile(profile);
            }
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
pub(super) fn observe_warm(
    shared: &Arc<Mutex<State>>,
    observer: super::warm_observer::Observer,
) -> Result<()> {
    shared
        .lock()
        .map_err(|_| anyhow::anyhow!("warm observer lifecycle unavailable"))?
        .warm_observer = Some(observer);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_refused_restore_never_overwrites_a_newer_operation() {
        assert!(restore_failure_applies(4, 4, false));
        // A Configure claimed the lifecycle meanwhile: it owns the phase.
        assert!(!restore_failure_applies(4, 4, true));
        assert!(!restore_failure_applies(5, 4, false));
    }
    #[test]
    fn gpu_revocation_releases_every_private_entry_the_owner_holds() {
        let digest = |byte| Sha256Digest::from_bytes([byte; 32]);
        let (compact, large, other) = (digest(1), digest(2), digest(9));
        let entries = [large, compact];
        assert_eq!(
            private_release_targets(entries, Some(compact), None, None),
            vec![compact]
        );
        // A warm of the other entry in progress is released too.
        assert_eq!(
            private_release_targets(entries, Some(compact), Some(large), None),
            vec![compact, large]
        );
        // The selected entry whose operation is still running is a target.
        assert_eq!(
            private_release_targets(entries, None, None, Some(large)),
            vec![large]
        );
        // A resident that is not a private entry is never touched here.
        assert!(private_release_targets(entries, Some(other), Some(other), None).is_empty());
        assert_eq!(
            private_release_targets(entries, Some(large), Some(large), Some(large)),
            vec![large]
        );
    }
    #[test]
    fn known_acquisition_cancellation_settles_but_unknown_native_drain_is_retained() -> Result<()> {
        for actual_drain in [false, true] {
            let shared = Arc::new(Mutex::new(State::default()));
            let (serial, original_cancel) =
                start(&shared, Sha256Digest::from_bytes([33; 32]), None)?;
            phase(
                &shared,
                serial,
                if actual_drain {
                    Availability::Draining
                } else {
                    Availability::Downloading
                },
                "original owned operation",
            )?;
            cancel_current(&mut shared.lock().unwrap());
            assert!(original_cancel.is_cancelled());
            assert_eq!(shared.lock().unwrap().serial, serial);
            complete(
                &shared,
                serial,
                &Err(anyhow::anyhow!("original operation returned")),
            );
            let settled = shared.lock().unwrap();
            assert!(!settled.busy);
            assert_eq!(
                settled.phase,
                if actual_drain {
                    Availability::Draining
                } else {
                    Availability::Requested
                }
            );
        }
        Ok(())
    }
    #[test]
    fn explicit_lifecycle_preserves_original_operation_and_refuses_stale_completion() -> Result<()>
    {
        let state = Arc::new(Mutex::new(State::default()));
        let profile = Sha256Digest::from_bytes([1; 32]);
        let (first, cancel) = start(&state, profile, None)?;
        assert!(start(&state, profile, None).is_err());
        cancel.cancel();
        assert!(phase(&state, first, Availability::Ready, "wrong success").is_err());
        complete(&state, first, &Err(anyhow::anyhow!("canceled")));
        let (second, _) = start(&state, Sha256Digest::from_bytes([2; 32]), None)?;
        assert_ne!(first, second);
        assert!(phase(&state, first, Availability::Ready, "stale").is_err());
        complete(&state, first, &Ok(()));
        assert!(state.lock().unwrap().busy);
        complete(&state, second, &Ok(()));
        assert!(!state.lock().unwrap().busy);
        Ok(())
    }

    #[test]
    fn expired_native_management_never_admits_background_effects() -> Result<()> {
        let state = Arc::new(Mutex::new(State::default()));
        let check: airk_https::admin_plane::NativeDispatchCheck =
            Arc::new(|| Err("admin_native_deadline"));
        assert!(start(&state, Sha256Digest::from_bytes([3; 32]), Some(&check)).is_err());
        let state = state.lock().unwrap();
        assert!(!state.busy);
        assert_eq!(state.serial, 0);
        assert_eq!(state.profile, None);
        Ok(())
    }
}
